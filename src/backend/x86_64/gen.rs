//! MIR to x86-64 for the native slice.
//!
//! Every function is emitted as its own routine with its own frame: one 64-bit
//! slot per temporary and per binding, `[rbp - 8 * (n + 1)]`, and the frame
//! rounded up to a multiple of 16 so `rsp` is 16-byte aligned at every `call`.
//!
//! Calling convention (private to the generated code):
//!
//! * arguments 1-6 in `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9`; more is refused;
//! * the result comes back in `rax`;
//! * the callee keeps nothing else: `rbp` is pushed and restored, everything
//!   else is caller-saved, so a caller cannot rely on any register over a call;
//! * `rsp` is 16-byte aligned before every `call`, and the callee's frame is a
//!   multiple of 16, so the guarantee holds all the way down;
//! * the caller removes its arguments (they live in registers, so there is
//!   nothing to remove beyond the scratch area it reserved before evaluating
//!   them).
//!
//! Arguments are evaluated left to right, the order the interpreter uses, into
//! a scratch area on the stack; only then are they loaded into registers. That
//! keeps a nested call inside an argument expression 16-byte aligned.

use std::collections::{HashMap, HashSet};

use super::encode::*;
use super::regalloc::ARGS;
use super::MAX_ARGS;
use super::unsupported;
use super::R9;
use crate::backend::request_url::Endpoint;
use super::{builtin, Builtin, Kind, Shape, TypedProgram};
use crate::ir::mir::*;
use crate::runtime::value::{
    TAG_BOOL, TAG_DICT, TAG_FLOAT, TAG_FUNCTION, TAG_INT, TAG_LIST, TAG_NULL, TAG_OBJECT, TAG_SET,
    TAG_STR, TAG_TUPLE,
};
use crate::runtime::Target;
use crate::scope::symbol::VarId;

/// A function this executable imports. Windows needs its table; the Linux
/// image has none.
#[derive(Debug, Clone)]
pub(crate) struct Import {
    pub(crate) dll: &'static str,
    pub(crate) name: &'static str,
    /// Offset in `.data` of the eight-byte slot the loader fills in.
    pub(crate) slot: u32,
}

/// A finished program image, before a platform writer turns it into a file.
pub(crate) struct Image {
    /// Entry point: an offset inside `text` (`<main>` is emitted first, so 0).
    pub(crate) entry: u64,
    pub(crate) text: Vec<u8>,
    pub(crate) data: Vec<u8>,
    /// `(position of an imm64 in text, offset in data)`
    pub(crate) data_fixups: Vec<(usize, u32)>,
    /// `(offset of an eight-byte cell in data, offset in data it names)`: the
    /// constant trees a build-time value needs, whose words are addresses.
    pub(crate) data_pointers: Vec<(u32, u32)>,
    pub(crate) imports: Vec<Import>,
}

impl Image {
    /// Fill in every immediate that names a data address, once the writer
    /// knows where the data lands in memory.
    pub(crate) fn patch(&mut self, data_address: u64) {
        for (position, offset) in &self.data_fixups {
            let value = data_address + *offset as u64;
            self.text[*position..*position + 8].copy_from_slice(&value.to_le_bytes());
        }
        for (at, offset) in &self.data_pointers {
            let value = data_address + *offset as u64;
            let at = *at as usize;
            self.data[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
    }
}

/// The constant pool: every string literal as `{ length: u64, bytes... }`, so
/// printing only needs the address.
#[derive(Default)]
pub(crate) struct Data {
    pub(crate) bytes: Vec<u8>,
    interned: HashMap<String, u32>,
    /// Words in `bytes` that name another offset in `bytes`; the writer adds
    /// the data section's base address to each once it knows it.
    pub(crate) pointers: Vec<(u32, u32)>,
}

/// The heap's first chunk, zeroed, in the image's writable data. It is only
/// the start: `runtime::heap` asks the operating system for another chunk when
/// this one is full, so the size here is no longer a limit on a program.
pub(crate) const ARENA_SIZE: u32 = 256 * 1024;

#[cfg(test)]
impl Data {
    /// The image's bytes and the data words that name other offsets, for a
    /// test that assembles its own program instead of compiling one.
    pub(crate) fn into_parts(self) -> (Vec<u8>, Vec<(u32, u32)>) {
        (self.bytes, self.pointers)
    }
}

impl Data {
    /// Reserve `size` zeroed bytes and return their offset. The collection
    /// runtime writes descriptors here at run time.
    pub(crate) fn reserve_arena(&mut self, size: usize) -> u32 {
        while self.bytes.len() % 8 != 0 {
            self.bytes.push(0);
        }
        let offset = self.bytes.len() as u32;
        self.bytes.resize(self.bytes.len() + size, 0);
        offset
    }

    pub(crate) fn intern(&mut self, text: &str) -> u32 {
        if let Some(offset) = self.interned.get(text) {
            return *offset;
        }
        while self.bytes.len() % 8 != 0 {
            self.bytes.push(0);
        }
        let offset = self.bytes.len() as u32;
        self.bytes
            .extend_from_slice(&(text.len() as u64).to_le_bytes());
        self.bytes.extend_from_slice(text.as_bytes());
        self.interned.insert(text.to_string(), offset);
        offset
    }

    /// Reserve `bytes` in the pool -- 8-byte aligned, so a word can be loaded
    /// from it -- and return their offset. The runtime's static tables use
    /// this.
    pub(crate) fn blob(&mut self, bytes: &[u8]) -> u32 {
        while self.bytes.len() % 8 != 0 {
            self.bytes.push(0);
        }
        let offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(bytes);
        offset
    }

    /// Mark the eight-byte word at `at` as naming `target`, another offset in
    /// the pool: the image writer turns it into an address once it knows where
    /// the data section lands. `at` has to be eight-byte aligned.
    pub(crate) fn add_pointer(&mut self, at: u32, target: u32) {
        debug_assert!(at % 8 == 0);
        self.pointers.push((at, target));
    }

    /// Reserve an eight-byte slot for a value the loader fills in.
    pub(crate) fn reserve_slot(&mut self) -> u32 {
        while self.bytes.len() % 8 != 0 {
            self.bytes.push(0);
        }
        let offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(&[0; 8]);
        offset
    }

    /// Reserve `count` contiguous eight-byte slots and return the offset of
    /// the first. The heap's free-list heads are indexed by size class, so
    /// they have to be one array.
    pub(crate) fn reserve_slots(&mut self, count: usize) -> u32 {
        while self.bytes.len() % 8 != 0 {
            self.bytes.push(0);
        }
        let offset = self.bytes.len() as u32;
        self.bytes.resize(self.bytes.len() + 8 * count, 0);
        offset
    }
}

/// One word of a constant JSON tree: a literal, or a data offset the image
/// writer turns into an address.
enum JsonWord {
    Imm(u64),
    Data(u32),
}

/// Serialize a parsed JSON value into the collection descriptors the runtime
/// reads: a list, or a dict whose pairs are `{ key, value }` with their tags.
/// Children are written first, so a parent's words can name them; the writer
/// fills the addresses in once it knows where the data section lands.
fn json_word(data: &mut Data, value: &crate::stdlib::json::Json) -> (u64, JsonWord) {
    use crate::runtime::value::{
        TAG_BOOL, TAG_DICT, TAG_FLOAT, TAG_INT, TAG_LIST, TAG_NULL, TAG_STR,
    };
    use crate::stdlib::json::Json;
    match value {
        Json::Null => (TAG_NULL, JsonWord::Imm(0)),
        Json::Bool(flag) => (TAG_BOOL, JsonWord::Imm(u64::from(*flag))),
        Json::Int(number) => (TAG_INT, JsonWord::Imm(*number as u64)),
        Json::Float(number) => (TAG_FLOAT, JsonWord::Imm(number.to_bits())),
        Json::Str(text) => (TAG_STR, JsonWord::Data(data.intern(text))),
        Json::Arr(items) => {
            let mut bytes = Vec::with_capacity(16 + 16 * items.len());
            bytes.extend_from_slice(&TAG_LIST.to_le_bytes());
            bytes.extend_from_slice(&(items.len() as u64).to_le_bytes());
            let mut fixups = Vec::new();
            for item in items {
                let (tag, word) = json_word(data, item);
                bytes.extend_from_slice(&tag.to_le_bytes());
                match word {
                    JsonWord::Imm(word) => bytes.extend_from_slice(&word.to_le_bytes()),
                    JsonWord::Data(offset) => {
                        fixups.push((bytes.len(), offset));
                        bytes.extend_from_slice(&0u64.to_le_bytes());
                    }
                }
            }
            let start = data.blob(&bytes);
            for (at, offset) in fixups {
                data.pointers.push((start + at as u32, offset));
            }
            (TAG_LIST, JsonWord::Data(start))
        }
        Json::Obj(members) => {
            let mut bytes = Vec::with_capacity(16 + 32 * members.len());
            bytes.extend_from_slice(&TAG_DICT.to_le_bytes());
            bytes.extend_from_slice(&(members.len() as u64).to_le_bytes());
            let mut fixups = Vec::new();
            for (key, member) in members {
                // The key is always text, so its tag is the string's.
                bytes.extend_from_slice(&TAG_STR.to_le_bytes());
                fixups.push((bytes.len(), data.intern(key)));
                bytes.extend_from_slice(&0u64.to_le_bytes());
                let (tag, word) = json_word(data, member);
                bytes.extend_from_slice(&tag.to_le_bytes());
                match word {
                    JsonWord::Imm(word) => bytes.extend_from_slice(&word.to_le_bytes()),
                    JsonWord::Data(offset) => {
                        fixups.push((bytes.len(), offset));
                        bytes.extend_from_slice(&0u64.to_le_bytes());
                    }
                }
            }
            let start = data.blob(&bytes);
            for (at, offset) in fixups {
                data.pointers.push((start + at as u32, offset));
            }
            (TAG_DICT, JsonWord::Data(start))
        }
    }
}

/// Leave a constant JSON tree in `rax`: a literal word, or the address of its
/// descriptor in the image's data.
fn json_constant(code: &mut Code, data: &mut Data, value: &crate::stdlib::json::Json) {
    match json_word(data, value).1 {
        JsonWord::Imm(word) => code.mov_imm64(RAX, word),
        JsonWord::Data(offset) => code.mov_data_address(RAX, offset),
    }
}

pub(crate) fn function_label(index: usize) -> String {
    format!("fn{index}")
}

pub(crate) fn block_label(index: usize, block: BlockId) -> String {
    format!("fn{index}.bb{block}")
}

impl TypedProgram {
    /// Call targets by name, for the code generator.
    pub(crate) fn clone_indexes(&self) -> HashMap<String, usize> {
        self.names
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), index))
            .collect()
    }
}

pub(crate) struct Slots {
    pub(crate) temps: HashMap<Temp, i32>,
    pub(crate) vars: HashMap<VarId, i32>,
    pub(crate) frame: u32,
}

pub(crate) fn slots(function: &MirFn) -> Slots {
    let mut temps = HashMap::new();
    let mut vars = HashMap::new();
    let mut used_temps = HashSet::new();
    let mut used_vars = HashSet::new();
    for param in &function.params {
        used_vars.insert(*param);
    }
    // A captured binding has a frame slot in this routine too, because the
    // prologue copies the value it closed over into it.
    for var in &function.captures {
        used_vars.insert(*var);
    }
    for block in &function.blocks {
        for instruction in &block.insts {
            if let Some(dest) = dest_of(instruction) {
                used_temps.insert(dest);
            }
            if let MirInst::StoreVar { var, .. } = instruction {
                used_vars.insert(*var);
            }
            if let MirInst::BindError { var } = instruction {
                used_vars.insert(*var);
            }
            // Destructuring writes its names directly, without a
            // `StoreVar`, so their slots are reserved from here.
            if let MirInst::Destructure { names, .. } = instruction {
                for var in names {
                    used_vars.insert(*var);
                }
            }
            for operand in operands_of(instruction) {
                match operand {
                    Operand::Temp(temp) => {
                        used_temps.insert(*temp);
                    }
                    Operand::Var(var) => {
                        used_vars.insert(*var);
                    }
                    _ => {}
                }
            }
        }
        if let Some(Terminator::Branch { cond, .. }) = &block.term {
            if let Operand::Temp(temp) = cond {
                used_temps.insert(*temp);
            }
            if let Operand::Var(var) = cond {
                used_vars.insert(*var);
            }
        }
        if let Some(Terminator::Return(Some(Operand::Temp(temp)))) = &block.term {
            used_temps.insert(*temp);
        }
        if let Some(Terminator::Return(Some(Operand::Var(var)))) = &block.term {
            used_vars.insert(*var);
        }
    }

    let mut frame = 0i32;
    // Every temporary a destination writes needs a slot even when nothing
    // ever reads it (the result of a discarded call has no kind): the store
    // happens regardless, and a missing slot used to panic the compiler.
    let mut sorted: Vec<Temp> = used_temps.into_iter().collect();
    sorted.sort_unstable();
    for temp in sorted {
        frame += 8;
        temps.insert(temp, -frame);
    }
    let mut sorted: Vec<VarId> = used_vars.into_iter().collect();
    sorted.sort_unstable();
    for var in sorted {
        frame += 8;
        vars.insert(var, -frame);
    }

    // Keep rsp 16-byte aligned at every `call`.
    let frame = ((frame as u32 + 15) / 16) * 16;
    Slots {
        temps,
        vars,
        frame: frame.max(16),
    }
}

fn dest_of(instruction: &MirInst) -> Option<Temp> {
    match instruction {
        MirInst::Binary { dest, .. }
        | MirInst::Compare { dest, .. }
        | MirInst::Not { dest, .. }
        | MirInst::Neg { dest, .. }
        | MirInst::Move { dest, .. }
        | MirInst::Call { dest, .. }
        | MirInst::List { dest, .. }
        | MirInst::Tuple { dest, .. }
        | MirInst::Set { dest, .. }
        | MirInst::Dict { dest, .. }
        | MirInst::Index { dest, .. }
        | MirInst::Field { dest, .. }
        | MirInst::Len { dest, .. }
        | MirInst::Items { dest, .. }
        | MirInst::LibCall { dest, .. }
        | MirInst::HttpGet { dest, .. }
        | MirInst::ErrorMatches { dest, .. } => Some(*dest),
        _ => None,
    }
}

/// The runtime tag each settled kind carries, for a check that has to name
/// the value's kind in its sentence. `Dynamic` has no single tag.
fn kind_tag(kind: Kind) -> Option<u64> {
    match kind {
        Kind::Int => Some(TAG_INT),
        Kind::Float => Some(TAG_FLOAT),
        Kind::Bool => Some(TAG_BOOL),
        Kind::Str => Some(TAG_STR),
        Kind::List => Some(TAG_LIST),
        Kind::Tuple => Some(TAG_TUPLE),
        Kind::Set => Some(TAG_SET),
        Kind::Dict => Some(TAG_DICT),
        Kind::Object => Some(TAG_OBJECT),
        Kind::Null => Some(TAG_NULL),
        Kind::Fn => Some(TAG_FUNCTION),
        Kind::Dynamic => None,
    }
}

fn operands_of(instruction: &MirInst) -> Vec<&Operand> {
    match instruction {
        MirInst::Binary { lhs, rhs, .. } | MirInst::Compare { lhs, rhs, .. } => vec![lhs, rhs],
        MirInst::Call { args, .. } | MirInst::LibCall { args, .. } => args.iter().collect(),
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
        MirInst::Len { value, .. } | MirInst::Items { value, .. } | MirInst::ToStr { value, .. } => {
            vec![value]
        }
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

/// The condition code for a float comparison, taken after `ucomisd lhs, rhs`
/// with the unordered case already branched away.
fn float_cc(op: &str) -> u8 {
    match op {
        "==" => CC_E,
        "!=" => CC_NE,
        "<" => CC_B,
        "<=" => CC_BE,
        ">" => CC_A,
        ">=" => CC_AE,
        _ => CC_E,
    }
}

fn compare_cc(op: &str) -> Option<u8> {
    Some(match op {
        "==" => CC_E,
        "!=" => CC_NE,
        "<" => CC_L,
        "<=" => CC_LE,
        ">" => CC_G,
        ">=" => CC_GE,
        _ => return None,
    })
}

/// A set member or dict key in literal form, for the compile-time
/// deduplication the interpreter's insertion-ordered containers need.
#[derive(PartialEq, Eq)]
enum DedupKey {
    Int(i64),
    Float(u64),
    Bool(bool),
    Str(String),
}

fn dedup_key(operand: &Operand) -> Result<DedupKey, String> {
    match operand {
        Operand::Const(Const::Int(value)) => Ok(DedupKey::Int(*value)),
        Operand::Const(Const::Float(value)) => Ok(DedupKey::Float(value.to_bits())),
        Operand::Const(Const::Bool(value)) => Ok(DedupKey::Bool(*value)),
        Operand::Const(Const::Str(value)) => Ok(DedupKey::Str(value.clone())),
        _ => Err(unsupported(
            "a set built from run-time values (only literal members are in the slice)",
        )),
    }
}

/// Deduplicate a set literal the way the interpreter's insertion-ordered set
/// does: a value keeps the position where it first appeared.
fn dedup_set(items: &[Operand]) -> Result<Vec<Operand>, String> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for item in items {
        let key = dedup_key(item)?;
        if !seen.contains(&key) {
            seen.push(key);
            out.push(item.clone());
        }
    }
    Ok(out)
}

/// Deduplicate a dict literal: an existing key keeps its first position and
/// takes the last value, as `IndexMap::insert` does.
fn dedup_dict(pairs: &[(Operand, Operand)]) -> Result<Vec<(Operand, Operand)>, String> {
    let mut out: Vec<(Operand, Operand)> = Vec::new();
    for (key, value) in pairs {
        let Operand::Const(Const::Str(text)) = key else {
            return Err(unsupported(
                "a dict with a key computed at run time (only string literals are in the slice)",
            ));
        };
        if let Some(slot) = out.iter_mut().find(
            |(existing, _)| matches!(existing, Operand::Const(Const::Str(other)) if other == text),
        ) {
            slot.1 = value.clone();
        } else {
            out.push((key.clone(), value.clone()));
        }
    }
    Ok(out)
}

pub(crate) struct Gen {
    pub(crate) kinds: HashMap<Temp, Kind>,
    pub(crate) var_kinds: HashMap<VarId, Kind>,
    /// The shape of what a collection temporary holds (see [`super::Typed`]).
    pub(crate) elems: HashMap<Temp, Shape>,
    /// The shape of what a collection binding holds.
    pub(crate) var_elems: HashMap<VarId, Shape>,
    /// Each function value's calling convention (see [`super::FnShape`]).
    pub(crate) fn_shapes: HashMap<Temp, super::FnShape>,
    pub(crate) var_fn_shapes: HashMap<VarId, super::FnShape>,
    /// The name of each routine, by index, so a function value's `print` text
    /// can be interned at build time.
    pub(crate) names: Vec<String>,
    /// The text `print`/`str` writes for a function value, once `analyze` has
    /// settled which routine it may hold.
    pub(crate) fn_labels: HashMap<Temp, String>,
    pub(crate) var_fn_labels: HashMap<VarId, String>,
    /// The bindings each routine closes over, by function index.
    pub(crate) fn_captures: Vec<Vec<VarId>>,
    /// The libraries the program imported, with their aliases, so a library
    /// call's name resolves the way the interpreter resolves it.
    pub(crate) libraries: Vec<(String, Option<String>)>,
    pub(crate) slots: HashMap<Temp, i32>,
    pub(crate) var_slots: HashMap<VarId, i32>,
    pub(crate) callees: HashMap<String, usize>,
    /// The functions the emitted `native_app_click` can call (App callbacks).
    pub(crate) app_callbacks: Vec<usize>,
    /// `.data` offset of the per-function capture descriptor slots; each slot
    /// is `8 * function index` bytes into this array.
    pub(crate) app_capture_slots: u32,
    /// A counter for labels only one instruction uses.
    pub(crate) site: u32,
    /// The function being emitted, for a `check_error` jump's label.
    pub(crate) function: usize,
    /// The platform this image is for: a host name is resolved only where the
    /// runtime links a resolver (Windows).
    pub(crate) target: Target,
    /// The `.data` slots the raise runtime keeps its state in.
    pub(crate) error_prefix: u32,
    pub(crate) error_identity: u32,
    pub(crate) error_payload: u32,
    /// Each routine's parameter kinds and result kind, so a call can box an
    /// argument for a dynamic parameter and a return can box a dynamic result.
    pub(crate) param_kinds: Vec<Vec<Kind>>,
    /// The parameters without a default, by routine index, so a call with the
    /// wrong count names the same range `E033` does.
    pub(crate) fn_required: Vec<usize>,
    pub(crate) result_kinds: Vec<Option<Kind>>,
    pub(crate) result_kind: Option<Kind>,
}

impl Gen {
    pub(crate) fn kind(&self, operand: &Operand) -> Result<Kind, String> {
        match operand {
            Operand::Const(Const::Int(_)) => Ok(Kind::Int),
            Operand::Const(Const::Bool(_)) => Ok(Kind::Bool),
            Operand::Const(Const::Str(_)) => Ok(Kind::Str),
            Operand::Const(Const::Float(_)) => Ok(Kind::Float),
            Operand::Const(Const::Null) => Ok(Kind::Null),
            Operand::Temp(temp) => self
                .kinds
                .get(temp)
                .copied()
                .ok_or_else(|| unsupported(&format!("the value in t{}", temp))),
            Operand::Var(var) => self
                .var_kinds
                .get(var)
                .copied()
                .ok_or_else(|| unsupported(&format!("the binding {}", var))),
            Operand::Name(name) => Err(unsupported(&format!("the run-time name \"{}\"", name))),
            Operand::Fn(_) => Ok(Kind::Fn),
        }
    }

    /// Load `operand` into `rax`.
    pub(crate) fn load(&self, code: &mut Code, data: &mut Data, operand: &Operand) {
        match operand {
            Operand::Const(Const::Int(value)) => code.mov_imm64(RAX, *value as u64),
            Operand::Const(Const::Bool(value)) => code.mov_imm64(RAX, u64::from(*value)),
            Operand::Const(Const::Str(text)) => {
                let descriptor = data.intern(text);
                code.mov_data_address(RAX, descriptor);
            }
            Operand::Const(Const::Float(value)) => code.mov_imm64(RAX, value.to_bits()),
            Operand::Temp(temp) => code.load(RAX, self.slots[temp]),
            Operand::Var(var) => code.load(RAX, self.var_slots[var]),
            // `null` is the empty payload: its word is zero.
            Operand::Const(Const::Null) => code.mov_imm32_zero(RAX, 0),
            // A function value is the routine's own address; a routine that
            // captures is a descriptor `{ code, captures... }` built here, so
            // each creation copies the values it closes over.
            Operand::Fn(index) => self.load_fn(code, data, *index),
            Operand::Name(_) => {}
        }
    }

    /// A function value in `rax`: the routine's own address, or a descriptor
    /// `{ code, captures... }` for a routine that closes over bindings. The
    /// captured values are copied from this frame where the value is made.
    fn load_fn(&self, code: &mut Code, data: &mut Data, index: usize) {
        let captures = self.fn_captures.get(index).cloned().unwrap_or_default();
        if captures.is_empty() {
            code.lea_label(RAX, &function_label(index));
            return;
        }
        code.mov_imm32(RDI, 8 * (1 + captures.len() as i32));
        code.call("rt_alloc");
        code.mov_rr(R11, RAX);
        code.lea_label(RAX, &function_label(index));
        code.store_ptr_disp32(R11, 0, RAX);
        for (position, var) in captures.iter().enumerate() {
            if let Some(slot) = self.var_slots.get(var) {
                code.load(RAX, *slot);
                code.store_ptr_disp32(R11, 8 + 8 * position as i32, RAX);
            }
        }
        code.mov_rr(RAX, R11);
    }

    /// The element kind of a collection operand, when the analyzer settled
    /// one. `sort` needs it to pick the runtime's comparison.
    fn elem_kind(&self, operand: &Operand) -> Option<Kind> {
        let shape = match operand {
            Operand::Temp(temp) => self.elems.get(temp),
            Operand::Var(var) => self.var_elems.get(var),
            _ => None,
        }?;
        let element = shape.element();
        if element.is_mixed() {
            // More than one kind: the answer is the element's own pair, so the
            // builtin has to dispatch on its tag at run time.
            Some(Kind::Dynamic)
        } else if element.is_unknown() {
            None
        } else {
            Some(element.kind())
        }
    }

    /// The next label number this instruction may need.
    fn next_site(&mut self) -> u32 {
        let site = self.site;
        self.site += 1;
        site
    }

    /// Load `operand` into SSE register `xmm` as a double, converting an int
    /// the way the interpreter promotes one.
    fn load_number(
        &self,
        code: &mut Code,
        data: &mut Data,
        operand: &Operand,
        xmm: u8,
    ) -> Result<(), String> {
        match self.kind(operand)? {
            Kind::Float => {
                self.load(code, data, operand);
                code.movq_xmm_gpr(xmm, RAX);
            }
            Kind::Int => {
                self.load(code, data, operand);
                code.cvtsi2sd(xmm, RAX);
            }
            other => {
                return Err(unsupported(&format!(
                    "arithmetic on a {} value",
                    other.name()
                )))
            }
        }
        Ok(())
    }

    /// Build a capture descriptor for every callback that closes over
    /// top-level bindings and store its address in that function's `.data`
    /// slot, so `native_app_click` can hand it to the callback in `r11` (N2).
    /// The descriptor copies the current frame's values, like a direct call.
    fn prepare_app_captures(&self, code: &mut Code) -> Result<(), String> {
        for &index in &self.app_callbacks {
            let Some(captures) = self.fn_captures.get(index) else {
                continue;
            };
            if captures.is_empty() {
                continue;
            }
            let mut slots = Vec::with_capacity(captures.len());
            for var in captures {
                let slot = self.var_slots.get(var).copied().ok_or_else(|| {
                    unsupported(
                        "an App callback that reads a top-level binding not held by the function that calls `App.run`",
                    )
                })?;
                slots.push(slot);
            }
            let size = 8 * (1 + captures.len() as i32);
            code.mov_imm32(RDI, size);
            code.call("rt_alloc");
            code.mov_rr(R11, RAX);
            code.lea_label(RAX, &function_label(index));
            code.store_ptr_disp32(R11, 0, RAX);
            for (position, slot) in slots.iter().enumerate() {
                code.load(RAX, *slot);
                code.store_ptr_disp32(R11, 8 + 8 * position as i32, RAX);
            }
            code.mov_data_address(RCX, self.app_capture_slots + 8 * index as u32);
            code.store_ptr(RCX, R11);
        }
        Ok(())
    }

    /// An `App` call: the window handle, the text, the coordinates (as
    /// doubles, so an int is widened) and the button's build-time id.
    fn app_call(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        name: &str,
        args: &[Operand],
    ) -> Result<(), String> {
        // macOS has no window runtime yet: every App call is refused there.
        if self.target == Target::MacX86_64 {
            return Err(unsupported(&format!(
                "the `App` call `{name}` on macOS"
            )));
        }
        // Linux has the N4-2 window so far: `screen`, `title`, `label`,
        // `button`, `set`, `close` and `run`. The rest still names a refusal
        // rather than a routine that does not exist.
        if self.target == Target::LinuxX86_64
            && !matches!(
                name,
                "screen" | "title" | "label" | "button" | "set" | "close" | "run"
            )
        {
            return Err(unsupported(&format!(
                "the `App` call `{name}` on Linux (N4-2 has `screen`, `title`, `label`, `button`, `set`, `close` and `run` only)"
            )));
        }
        match name {
            "screen" => {
                self.load_number(code, data, &args[0], XMM0)?;
                self.load_number(code, data, &args[1], XMM1)?;
                code.movq_gpr_xmm(RDI, XMM0);
                code.movq_gpr_xmm(RSI, XMM1);
                code.call("rt_app_screen");
            }
            "title" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load(code, data, &args[1]);
                code.mov_rr(RSI, RAX);
                code.call("rt_app_title");
            }
            "run" | "close" => {
                if name == "run" {
                    self.prepare_app_captures(code)?;
                }
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.call(if name == "run" {
                    "rt_app_run"
                } else {
                    "rt_app_close"
                });
            }
            // Every widget goes through one runtime routine: `rdi` the
            // window handle, `rsi` the kind (1 label, 2 button, 3 input,
            // 4 textarea, 5 checkbox), `rdx` the caption or 0, `rcx`/`r8` the
            // `x`/`y` bits, `r9` the width bits (0 asks the runtime for the
            // caption's own width), `r10` the height bits (0 likewise) and
            // `r11` a button's build-time id.
            "input" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, 3);
                code.xor_rr(RDX, RDX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                self.load_number(code, data, &args[3], XMM2)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                code.movq_gpr_xmm(R9, XMM2);
                code.xor_rr(R10, R10);
                code.xor_rr(R11, R11);
                code.call("rt_app_widget");
            }
            "textarea" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, 4);
                code.xor_rr(RDX, RDX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                self.load_number(code, data, &args[3], XMM2)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                code.movq_gpr_xmm(R9, XMM2);
                self.load_number(code, data, &args[4], XMM0)?;
                code.movq_gpr_xmm(R10, XMM0);
                code.xor_rr(R11, R11);
                code.call("rt_app_widget");
            }
            "checkbox" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, 5);
                self.load(code, data, &args[1]);
                code.mov_rr(RDX, RAX);
                self.load_number(code, data, &args[2], XMM0)?;
                self.load_number(code, data, &args[3], XMM1)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                code.xor_rr(R9, R9);
                code.xor_rr(R10, R10);
                code.xor_rr(R11, R11);
                code.call("rt_app_widget");
            }
            // The list widgets (step 8K-2): `choice` and `listbox` hand their
            // items list in the caption slot (`rdx`), the kind picks the
            // Win32 control; a choice has the interpreter's fixed size, a
            // listbox takes the width and height it was given.
            "choice" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, 6);
                self.load(code, data, &args[1]);
                code.mov_rr(RDX, RAX);
                self.load_number(code, data, &args[2], XMM0)?;
                self.load_number(code, data, &args[3], XMM1)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                code.xor_rr(R9, R9);
                code.xor_rr(R10, R10);
                code.xor_rr(R11, R11);
                code.call("rt_app_widget");
            }
            "listbox" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, 7);
                self.load(code, data, &args[1]);
                code.mov_rr(RDX, RAX);
                self.load_number(code, data, &args[2], XMM0)?;
                self.load_number(code, data, &args[3], XMM1)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                self.load_number(code, data, &args[4], XMM0)?;
                code.movq_gpr_xmm(R9, XMM0);
                self.load_number(code, data, &args[5], XMM0)?;
                code.movq_gpr_xmm(R10, XMM0);
                code.xor_rr(R11, R11);
                code.call("rt_app_widget");
            }
            // The table widgets (step 8K-3): `table` builds its control from
            // the headers and rows lists, `cell` answers a cell's text and
            // `set_cell` writes any value as text.
            "table" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load(code, data, &args[1]);
                code.mov_rr(RSI, RAX);
                self.load(code, data, &args[2]);
                code.mov_rr(RDX, RAX);
                self.load_number(code, data, &args[3], XMM0)?;
                self.load_number(code, data, &args[4], XMM1)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                self.load_number(code, data, &args[5], XMM0)?;
                code.movq_gpr_xmm(R9, XMM0);
                self.load_number(code, data, &args[6], XMM0)?;
                code.movq_gpr_xmm(R10, XMM0);
                code.call("rt_app_table");
            }
            "cell" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                code.movq_gpr_xmm(RSI, XMM0);
                self.load_number(code, data, &args[2], XMM0)?;
                code.movq_gpr_xmm(RDX, XMM0);
                code.call("rt_app_cell");
            }
            "set_cell" => {
                self.load_tagged(code, data, &args[3])?;
                code.mov_rr(RCX, RDI);
                code.mov_rr(R8, RDX);
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                code.movq_gpr_xmm(RSI, XMM0);
                self.load_number(code, data, &args[2], XMM0)?;
                code.movq_gpr_xmm(RDX, XMM0);
                code.call("rt_app_set_cell");
            }
            // The image and canvas widgets (step 8K-4): `image` reads the
            // picture's own size in the runtime and makes the widget that big;
            // `canvas` makes a drawable child window; the drawing calls hand
            // their numbers (as double bits) and their colour text.
            "image" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load(code, data, &args[1]);
                code.mov_rr(RSI, RAX);
                self.load_number(code, data, &args[2], XMM0)?;
                code.movq_gpr_xmm(RDX, XMM0);
                self.load_number(code, data, &args[3], XMM0)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.call("rt_app_image");
            }
            "canvas" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                code.movq_gpr_xmm(RSI, XMM0);
                code.movq_gpr_xmm(RDX, XMM1);
                self.load_number(code, data, &args[3], XMM0)?;
                code.movq_gpr_xmm(RCX, XMM0);
                self.load_number(code, data, &args[4], XMM0)?;
                code.movq_gpr_xmm(R8, XMM0);
                code.call("rt_app_canvas");
            }
            "rect" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                code.movq_gpr_xmm(RSI, XMM0);
                code.movq_gpr_xmm(RDX, XMM1);
                self.load_number(code, data, &args[3], XMM0)?;
                code.movq_gpr_xmm(RCX, XMM0);
                self.load_number(code, data, &args[4], XMM0)?;
                code.movq_gpr_xmm(R8, XMM0);
                self.load(code, data, &args[5]);
                code.mov_rr(R9, RAX);
                code.call("rt_app_rect");
            }
            "circle" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                code.movq_gpr_xmm(RSI, XMM0);
                code.movq_gpr_xmm(RDX, XMM1);
                self.load_number(code, data, &args[3], XMM0)?;
                code.movq_gpr_xmm(RCX, XMM0);
                self.load(code, data, &args[4]);
                code.mov_rr(R8, RAX);
                code.call("rt_app_circle");
            }
            "line" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                code.movq_gpr_xmm(RSI, XMM0);
                code.movq_gpr_xmm(RDX, XMM1);
                self.load_number(code, data, &args[3], XMM0)?;
                code.movq_gpr_xmm(RCX, XMM0);
                self.load_number(code, data, &args[4], XMM0)?;
                code.movq_gpr_xmm(R8, XMM0);
                self.load(code, data, &args[5]);
                code.mov_rr(R9, RAX);
                code.call("rt_app_line");
            }
            "text" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                code.movq_gpr_xmm(RSI, XMM0);
                self.load_number(code, data, &args[2], XMM0)?;
                code.movq_gpr_xmm(RDX, XMM0);
                self.load(code, data, &args[3]);
                code.mov_rr(RCX, RAX);
                self.load(code, data, &args[4]);
                code.mov_rr(R8, RAX);
                code.call("rt_app_text");
            }
            "clear" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.call("rt_app_clear");
            }
            // `App.items(widget)` -> list of text; `App.set_items(widget,
            // list)` replaces them (the runtime keeps a still-present
            // selection).
            "items" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.call("rt_app_items");
            }
            "set_items" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load(code, data, &args[1]);
                code.mov_rr(RSI, RAX);
                code.call("rt_app_set_items");
            }
            // `App.get(widget)`: the runtime answers a fresh `{tag, word}`
            // pair, so the value keeps its kind (text, or a checkbox's bool).
            "get" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.call("rt_app_get");
            }
            // `App.set(widget, value)`: the value's tag travels beside its
            // word, and a dynamic value is the pair itself.
            "set" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                let kind = self.kind(&args[1])?;
                self.load(code, data, &args[1]);
                if kind == Kind::Dynamic {
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(RSI, R10, 8);
                    code.load_ptr_disp32(RDX, R10, 0);
                } else {
                    code.mov_rr(RSI, RAX);
                    code.mov_imm32(RDX, kind.tag() as i32);
                }
                code.call("rt_app_set");
            }
            // The style calls (step 8K-5): `number` takes a value's tag and
            // word and answers a fresh pair, `color` takes the colour texts
            // (0 for a `null`), `font` the name and the size bits.
            "number" => {
                let kind = self.kind(&args[0])?;
                self.load(code, data, &args[0]);
                if kind == Kind::Dynamic {
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(RDI, R10, 0);
                    code.load_ptr_disp32(RSI, R10, 8);
                } else {
                    code.mov_rr(RSI, RAX);
                    code.mov_imm32(RDI, kind.tag() as i32);
                }
                code.call("rt_app_number");
            }
            "color" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                if self.kind(&args[1])? == Kind::Null {
                    code.xor_rr(RSI, RSI);
                } else {
                    self.load(code, data, &args[1]);
                    code.mov_rr(RSI, RAX);
                }
                if args.len() > 2 && self.kind(&args[2])? != Kind::Null {
                    self.load(code, data, &args[2]);
                    code.mov_rr(RDX, RAX);
                } else {
                    code.xor_rr(RDX, RDX);
                }
                code.call("rt_app_color_set");
            }
            "font" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load(code, data, &args[1]);
                code.mov_rr(RSI, RAX);
                self.load_number(code, data, &args[2], XMM0)?;
                code.movq_gpr_xmm(RDX, XMM0);
                code.call("rt_app_font_set");
            }
            // The events (step 8K-6): the callback's build-time id travels
            // to the runtime, which calls `native_app_click` when the key
            // arrives or the timer fires.
            "on_key" | "every" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                if name == "on_key" {
                    self.load(code, data, &args[1]);
                    code.mov_rr(RSI, RAX);
                } else {
                    self.load_number(code, data, &args[1], XMM0)?;
                    code.movq_gpr_xmm(RSI, XMM0);
                }
                let id = match &args[2] {
                    Operand::Const(Const::Str(callback)) => {
                        match self.callees.get(callback.as_str()).copied() {
                            Some(index) => {
                                crate::backend::app::FIRST_BUTTON_ID + index as i32
                            }
                            None => {
                                return Err(unsupported(&format!(
                                    "an {name} whose callback \"{callback}\" is not a function of this program"
                                )))
                            }
                        }
                    }
                    _ => {
                        return Err(unsupported(&format!(
                            "an {name} whose callback is not a function name written as text"
                        )))
                    }
                };
                code.mov_imm32(RDX, id);
                code.call(if name == "on_key" {
                    "rt_app_on_key"
                } else {
                    "rt_app_every"
                });
            }
            "move" | "resize" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load_number(code, data, &args[1], XMM0)?;
                self.load_number(code, data, &args[2], XMM1)?;
                code.movq_gpr_xmm(RSI, XMM0);
                code.movq_gpr_xmm(RDX, XMM1);
                code.call(if name == "move" {
                    "rt_app_move"
                } else {
                    "rt_app_size"
                });
            }
            "show" | "hide" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, i32::from(name == "show"));
                code.call("rt_app_show");
            }
            "enable" | "disable" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.mov_imm32(RSI, i32::from(name == "enable"));
                code.call("rt_app_enable");
            }
            // The dialogs (step 8K-1): a popup with its text, a Yes/No popup,
            // and the system's file chooser.
            "message" | "ask" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                code.call(if name == "message" {
                    "rt_app_message"
                } else {
                    "rt_app_ask"
                });
            }
            "pick_file" => {
                code.call("rt_app_pick_file");
            }
            "label" | "button" => {
                self.load(code, data, &args[0]);
                code.mov_rr(RDI, RAX);
                self.load(code, data, &args[1]);
                code.mov_rr(RDX, RAX);
                self.load_number(code, data, &args[2], XMM0)?;
                self.load_number(code, data, &args[3], XMM1)?;
                code.movq_gpr_xmm(RCX, XMM0);
                code.movq_gpr_xmm(R8, XMM1);
                code.xor_rr(R9, R9);
                code.xor_rr(R10, R10);
                if name == "label" {
                    code.xor_rr(R11, R11);
                    code.mov_imm32(RSI, 1);
                    code.call("rt_app_widget");
                } else {
                    code.mov_imm32(RSI, 2);
                    code.mov_imm64(R9, 100f64.to_bits());
                    code.mov_imm64(R10, 28f64.to_bits());
                    // The button's id names its callback: `native_app_click`
                    // compares `100 + the callback's index`, and a button
                    // with no callback takes `0`, which no branch answers.
                    let id = match args.get(4) {
                        Some(Operand::Const(Const::Str(callback))) => {
                            match self.callees.get(callback.as_str()).copied() {
                                Some(index) => crate::backend::app::FIRST_BUTTON_ID + index as i32,
                                None => {
                                    return Err(unsupported(&format!(
                                        "a button whose callback \"{callback}\" is not a function of this program"
                                    )))
                                }
                            }
                        }
                        Some(_) => {
                            return Err(unsupported(
                                "a button whose callback is not written as text",
                            ))
                        }
                        None => 0,
                    };
                    code.mov_imm32(R11, id);
                    code.call("rt_app_widget");
                }
            }
            other => {
                return Err(unsupported(&format!(
                    "a library call to \"app\" ၏ \"{other}\""
                )))
            }
        }
        Ok(())
    }

    /// Load `operand` as one collection element: its word in `rdx` and its
    /// tag in `rdi`. A dynamic read already holds the address of the element's
    /// own `{ tag, word }` pair, so both come from that pair; otherwise the
    /// tag is the static kind. One register pair serves every literal and
    /// runtime write, so the tag always reaches the descriptor unchanged.
    fn load_tagged(
        &self,
        code: &mut Code,
        data: &mut Data,
        operand: &Operand,
    ) -> Result<(), String> {
        let kind = self.kind(operand)?;
        self.load(code, data, operand);
        if kind == Kind::Dynamic {
            code.mov_rr(R10, RAX);
            code.load_ptr_disp32(RDI, R10, 0);
            code.load_ptr_disp32(RDX, R10, 8);
        } else {
            code.mov_rr(RDX, RAX);
            code.mov_imm32(RDI, kind.tag() as i32);
        }
        Ok(())
    }

    /// Load `operand` as a `{ tag, word }` pair: the tag in `r9` and the word
    /// in `r10`. A dynamic value already is such a pair; a settled one is
    /// boxed by its own kind.
    fn load_pair(
        &self,
        code: &mut Code,
        data: &mut Data,
        operand: &Operand,
    ) -> Result<(), String> {
        let kind = self.kind(operand)?;
        self.load(code, data, operand);
        if kind == Kind::Dynamic {
            code.mov_rr(R11, RAX);
            code.load_ptr_disp32(R9, R11, 0);
            code.load_ptr_disp32(R10, R11, 8);
        } else {
            code.mov_rr(R10, RAX);
            code.mov_imm32(R9, kind.tag() as i32);
        }
        Ok(())
    }

    /// Raise a run-time error whose whole sentence is written here. The caller's
    /// `CheckError` unwinds the failure after the instruction finishes.
    pub(crate) fn raise_static(&self, code: &mut Code, data: &mut Data, identity: &str, message: &str) {
        let message = data.intern(message);
        code.mov_data_address(RAX, message);
        let identity = data.intern(identity);
        code.mov_data_address(RCX, identity);
        code.call("rt_raise_panic");
        code.mov_imm32_zero(RAX, 0);
    }

    /// Raise the value model's `E144` for a file call whose path value is not
    /// text: the sentence names the function, the line and the path's display
    /// text (`to_str` spells any value).
    fn raise_file_path(
        &self,
        code: &mut Code,
        data: &mut Data,
        arg: &Operand,
        func: &str,
        line: usize,
    ) -> Result<(), String> {
        self.to_str(code, data, arg)?;
        code.mov_rr(RCX, RAX);
        let prefix = data.intern(&format!(
            "E144 လိုင်း {} တွင် \"{}\" အလုပ်၏ ဖိုင် လမ်းကြောင်းသည် စာသား ဖြစ်ရပါမည်၊ ",
            line, func
        ));
        code.mov_data_address(RAX, prefix);
        code.call("rt_concat_str");
        code.mov_rr(R8, RAX);
        let suffix = data.intern(" ပေးထားပါသည်။");
        code.mov_data_address(RCX, suffix);
        code.mov_rr(RAX, R8);
        code.call("rt_concat_str");
        code.mov_rr(R8, RAX);
        let identity = data.intern("E144");
        code.mov_data_address(RCX, identity);
        code.mov_rr(RAX, R8);
        code.call("rt_raise_panic");
        code.mov_imm32_zero(RAX, 0);
        Ok(())
    }

    /// Raise the value model's no-line `E110` for a builtin given a `null`: its
    /// sentence is `E110 <name>() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်` (or the
    /// builtin's own wording, which the caller passes through `name`).
    fn raise_e110_null(&self, code: &mut Code, data: &mut Data, name: &str) {
        let message = crate::shared::errors::builtin_error(
            None,
            name,
            &crate::shared::errors::number_needed_detail("null"),
        );
        self.raise_static(code, data, "E110", &message);
    }

    /// Raise `E110` for the value whose tag is in `r9`: `prefix` + the kind's
    /// Myanmar name + `suffix`, the sentence the value model writes.
    fn raise_e110_kind(&self, code: &mut Code, data: &mut Data, prefix: &str, suffix: &str) {
        let prefix = data.intern(prefix);
        code.mov_data_address(RDI, prefix);
        let suffix = data.intern(suffix);
        code.mov_data_address(RSI, suffix);
        code.mov_rr(RDX, R9);
        code.call("rt_e110_builtin");
    }

    /// Raise the value model's `E048` at run time with the statement's line.
    fn index_error(&self, code: &mut Code, data: &mut Data, line: usize) {
        let message = format!(
            "E048 လိုင်း {} တွင် အညွှန်းသည် ကိန်းပြည့် ဖြစ်ရပါမည်။",
            line
        );
        self.raise_static(code, data, "E048", &message);
    }

    /// Refuse an index operand whose kind is settled at build time and is not
    /// an int, a float or dynamic (nor a text key for a dict). Answers whether
    /// it raised `E048`.
    fn index_kind_refused(
        &self,
        code: &mut Code,
        data: &mut Data,
        operand: &Operand,
        line: usize,
        allow_str: bool,
    ) -> Result<bool, String> {
        match self.kind(operand)? {
            Kind::Int | Kind::Float | Kind::Dynamic => Ok(false),
            Kind::Str if allow_str => Ok(false),
            _ => {
                self.index_error(code, data, line);
                Ok(true)
            }
        }
    }

    /// Check a float index held in `rax`: an integral float becomes the int in
    /// `rax`; a fractional one raises `E048`, and then jumps to `skip` when one
    /// is given.
    fn float_index_to_int(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        line: usize,
        skip: Option<&str>,
    ) {
        let site = self.next_site();
        let fail = format!("index_float_fail_{site}");
        let done = format!("index_float_done_{site}");
        code.movq_xmm_gpr(XMM0, RAX);
        code.cvttsd2si(RCX, XMM0);
        code.cvtsi2sd(XMM1, RCX);
        code.ucomisd(XMM0, XMM1);
        code.jcc(CC_P, &fail);
        code.jcc(CC_NE, &fail);
        code.mov_rr(RAX, RCX);
        code.jmp(&done);
        code.label(&fail);
        self.index_error(code, data, line);
        code.mov_imm32_zero(RAX, 0);
        if let Some(skip) = skip {
            code.jmp(skip);
        }
        code.label(&done);
    }

    /// Load an index operand and leave its integer value in `rax`. An int is
    /// used as it is; an integral float becomes an int; a dynamic value is
    /// unpacked and checked by its tag; anything else raises `E048`. When
    /// `skip` is given, a failed check jumps there.
    fn load_int_index(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        operand: &Operand,
        line: usize,
        skip: Option<&str>,
    ) -> Result<(), String> {
        let kind = self.kind(operand)?;
        self.load(code, data, operand);
        match kind {
            Kind::Int | Kind::Str => {}
            Kind::Float => self.float_index_to_int(code, data, line, skip),
            Kind::Dynamic => {
                let site = self.next_site();
                let int_label = format!("index_dyn_int_{site}");
                let float_label = format!("index_dyn_float_{site}");
                let bad_label = format!("index_dyn_bad_{site}");
                let done = format!("index_dyn_done_{site}");
                code.mov_rr(R10, RAX);
                code.load_ptr_disp32(R9, R10, 0);
                code.load_ptr_disp32(R8, R10, 8);
                code.cmp_imm32(R9, TAG_INT as i32);
                code.jcc(CC_E, &int_label);
                code.cmp_imm32(R9, TAG_FLOAT as i32);
                code.jcc(CC_E, &float_label);
                code.jmp(&bad_label);
                code.label(&int_label);
                code.mov_rr(RAX, R8);
                code.jmp(&done);
                code.label(&float_label);
                code.mov_rr(RAX, R8);
                self.float_index_to_int(code, data, line, skip);
                code.jmp(&done);
                code.label(&bad_label);
                self.index_error(code, data, line);
                code.mov_imm32_zero(RAX, 0);
                if let Some(skip) = skip {
                    code.jmp(skip);
                }
                code.label(&done);
            }
            _ => {
                self.index_error(code, data, line);
                code.mov_imm32_zero(RAX, 0);
                if let Some(skip) = skip {
                    code.jmp(skip);
                }
            }
        }
        Ok(())
    }

    fn store(&self, code: &mut Code, operand: &Operand) {
        match operand {
            Operand::Temp(temp) => code.store(self.slots[temp], RAX),
            Operand::Var(var) => code.store(self.var_slots[var], RAX),
            _ => {}
        }
    }

    /// Store the value in `rax` into `dest`. A dynamic destination holds a
    /// `{ tag, word }` pair, so a settled value is boxed with its own tag.
    fn store_typed(&self, code: &mut Code, dest: &Operand, value_kind: Kind) {
        if self.kind(dest).ok() == Some(Kind::Dynamic) && value_kind != Kind::Dynamic {
            code.mov_imm32(RDI, value_kind.tag() as i32);
            code.call("rt_pair_make");
        }
        self.store(code, dest);
    }

    /// Leave the address `rt_net_connect` takes in `rax`: the sixteen bytes of
    /// a dotted address, from the image's data, or the address `rt_net_lookup`
    /// resolves where the request is sent. A Linux program links no resolver,
    /// so a host name is refused before a byte is written.
    fn endpoint_address(
        &self,
        code: &mut Code,
        data: &mut Data,
        endpoint: &Endpoint,
    ) -> Result<(), String> {
        if let Some(bytes) = endpoint.sockaddr() {
            let offset = data.blob(&bytes);
            code.mov_data_address(RAX, offset);
            return Ok(());
        }
        let name = endpoint
            .name()
            .expect("a host that is not an address is a name");
        let text = data.intern(name);
        code.mov_data_address(RDI, text);
        code.mov_imm32_zero(RSI, u32::from(endpoint.port()));
        code.call("rt_net_lookup");
        Ok(())
    }

    /// The seven-word parts block `rt_winhttp_request` reads: method, host,
    /// port, target, extra headers (or 0), failure message and identity. The
    /// body descriptor, when there is one, travels in `rsi`.
    fn winhttp_block(
        &self,
        data: &mut Data,
        endpoint: &Endpoint,
        method: &str,
        message: &str,
        identity: &str,
    ) -> u32 {
        let method_off = data.intern(method);
        let host_off = data.intern(&endpoint.connect_host());
        let target_off = data.intern(endpoint.target());
        let headers = endpoint.winhttp_headers(method == "POST");
        let headers_off = if headers.is_empty() {
            0
        } else {
            data.intern(&headers)
        };
        let message_off = data.intern(message);
        let identity_off = data.intern(identity);
        let mut block = Vec::with_capacity(56);
        block.extend_from_slice(&0u64.to_le_bytes());
        block.extend_from_slice(&0u64.to_le_bytes());
        block.extend_from_slice(&u64::from(endpoint.port()).to_le_bytes());
        block.extend_from_slice(&0u64.to_le_bytes());
        block.extend_from_slice(&0u64.to_le_bytes());
        block.extend_from_slice(&0u64.to_le_bytes());
        block.extend_from_slice(&0u64.to_le_bytes());
        let at = data.blob(&block);
        data.add_pointer(at, method_off);
        data.add_pointer(at + 8, host_off);
        data.add_pointer(at + 24, target_off);
        if headers_off != 0 {
            data.add_pointer(at + 32, headers_off);
        }
        data.add_pointer(at + 40, message_off);
        data.add_pointer(at + 48, identity_off);
        at
    }

    /// After the URL value is loaded into `rax`, leave it in the pair the
    /// run-time URL routines take: `rdi` its tag, `rsi` its word. A value
    /// read at run time carries its tag beside its word; a known text is
    /// tagged `TAG_STR` here.
    fn url_tag_word(&self, code: &mut Code, kind: Kind) {
        match kind {
            Kind::Dynamic => {
                code.mov_rr(R10, RAX);
                code.load_ptr_disp32(RDI, R10, 0);
                code.load_ptr_disp32(RSI, R10, 8);
            }
            _ => {
                code.mov_rr(RSI, RAX);
                code.mov_imm32(RDI, kind.tag() as i32);
            }
        }
    }

    /// Load the value of one raise state slot into `rax`.
    fn load_error(&self, code: &mut Code, slot: u32) {
        code.mov_data_address(RCX, slot);
        code.load_ptr(RAX, RCX);
    }

    /// Store `rax` into one raise state slot.
    fn store_error(&self, code: &mut Code, slot: u32) {
        code.mov_data_address(RCX, slot);
        code.store_ptr(RCX, RAX);
    }

    pub(crate) fn instruction(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        instruction: &MirInst,
    ) -> Result<(), String> {
        match instruction {
            MirInst::Move { dest, value } => {
                if self.kinds.get(dest) == Some(&Kind::Dynamic) {
                    let value_kind = self.kind(value)?;
                    self.load(code, data, value);
                    self.store_typed(code, &Operand::Temp(*dest), value_kind);
                } else {
                    self.load(code, data, value);
                    self.store(code, &Operand::Temp(*dest));
                }
            }
            MirInst::Binary {
                dest,
                op,
                lhs,
                rhs,
                line,
                target,
            } => {
                let result = self.kinds.get(dest).copied().ok_or_else(|| {
                    unsupported(&format!(
                        "the value in t{} (its kind could not be worked out)",
                        dest
                    ))
                })?;
                // A pair with no arithmetic -- `null`, an object, a bool, a
                // collection, a function, or a string beside anything but a
                // string with `+` -- is the interpreter's `E040`, written here
                // with the line, then the jump to the handler. The result slot
                // is never read.
                let left_kind = self.kind(lhs)?;
                let right_kind = self.kind(rhs)?;
                let numeric = |kind: Kind| matches!(kind, Kind::Int | Kind::Float);
                let valid = left_kind == Kind::Dynamic
                    || right_kind == Kind::Dynamic
                    || (numeric(left_kind) && numeric(right_kind))
                    || (*op == '+' && left_kind == Kind::Str && right_kind == Kind::Str);
                if !valid {
                    let message = format!(
                        "E040 လိုင်း {} တွင် {} နှင့် {} ကို {}၍မရပါ။",
                        line,
                        left_kind.mm_name(),
                        right_kind.mm_name(),
                        crate::value::op_name_mm(*op)
                    );
                    let message = data.intern(&message);
                    code.mov_data_address(RAX, message);
                    let identity = data.intern("E040");
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    return Ok(());
                }
                // Arithmetic over a value read out of a mixed collection: the
                // operator and the two tags go to the runtime, which answers
                // a fresh pair or raises the value model's sentence.
                if result == Kind::Dynamic {
                    let op_code = match op {
                        '+' => 0,
                        '-' => 1,
                        '*' => 2,
                        '/' => 3,
                        '%' => 4,
                        other => {
                            return Err(unsupported(&format!("the operator '{}'", other)))
                        }
                    };
                    self.load_tagged(code, data, lhs)?;
                    code.push(RDI);
                    code.push(RDX);
                    self.load_tagged(code, data, rhs)?;
                    code.mov_rr(R8, RDX);
                    code.mov_rr(RCX, RDI);
                    code.pop(RDX);
                    code.pop(RSI);
                    code.mov_imm32(RDI, op_code);
                    code.mov_imm32(R9, *line as i32);
                    code.call("rt_dyn_arith");
                    // The helper leaves a pending error when the two tags have
                    // no such arithmetic, so the value is only stored on the
                    // path that did not raise.
                    let raised = format!("dyn_arith_ok_{}", self.next_site());
                    // `rax` holds the answer, so the pending error is read
                    // into a scratch register that no helper touches.
                    code.mov_data_address(RCX, self.error_identity);
                    code.load_ptr(R11, RCX);
                    code.test_rr(R11, R11);
                    code.jcc(CC_E, &raised);
                    code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    code.label(&raised);
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                // Two strings join with `+`: the runtime copies both byte
                // ranges into a fresh arena string. Constant pairs are folded
                // when the optimiser runs, so this is the `--no-opt` path too,
                // and a run-time operand always comes here.
                if *op == '+' && result == Kind::Str {
                    self.load(code, data, lhs);
                    code.push(RAX);
                    self.load(code, data, rhs);
                    code.mov_rr(RCX, RAX);
                    code.pop(RAX);
                    code.call("rt_concat_str");
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                if *op == '/' || result == Kind::Float {
                    self.load_number(code, data, lhs, XMM0)?;
                    self.load_number(code, data, rhs, XMM1)?;
                    match op {
                        '+' => code.addsd(XMM0, XMM1),
                        '-' => code.subsd(XMM0, XMM1),
                        '*' => code.mulsd(XMM0, XMM1),
                        '%' => {
                            // No SSE remainder: the runtime's x87 `fprem`
                            // routine computes the interpreter's `rem_euclid`
                            // over the two promoted doubles. Its own zero check
                            // never fires: the `guard_zero` emitted before this
                            // instruction already raised `E039`.
                            code.movq_gpr_xmm(RAX, XMM0);
                            code.movq_gpr_xmm(RCX, XMM1);
                            code.call("rt_rem_float");
                            self.store(code, &Operand::Temp(*dest));
                            return Ok(());
                        }
                        '/' => code.divsd(XMM0, XMM1),
                        other => return Err(unsupported(&format!("the operator '{}'", other))),
                    }
                    code.movq_gpr_xmm(RAX, XMM0);
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                self.load(code, data, lhs);
                code.push(RAX);
                self.load(code, data, rhs);
                code.mov_rr(RCX, RAX);
                code.pop(RAX);
                match op {
                    '+' => code.add_rr(RAX, RCX),
                    '-' => code.sub_rr(RAX, RCX),
                    '*' => code.imul_rr(RAX, RCX),
                    '%' => self.remainder(code, false),
                    '/' => {
                        // The zero divisor was already refused by the
                        // `guard_zero` before this instruction.
                        code.cvtsi2sd(XMM0, RAX);
                        code.cvtsi2sd(XMM1, RCX);
                        code.divsd(XMM0, XMM1);
                        code.movq_gpr_xmm(RAX, XMM0);
                    }
                    other => return Err(unsupported(&format!("the operator '{}'", other))),
                }
                self.store(code, &Operand::Temp(*dest));
            }
            MirInst::Compare {
                dest,
                op,
                lhs,
                rhs,
                line,
                target,
            } => {
                let cc = compare_cc(op)
                    .ok_or_else(|| unsupported(&format!("the comparison \"{}\"", op)))?;
                let left = self.kind(lhs)?;
                let right = self.kind(rhs)?;
                let ordered = !matches!(op.as_str(), "==" | "!=");
                // A value read out of a mixed collection carries its tag, so
                // equality and ordering are settled by the runtime's own rule
                // (`rt_value_eq` / `rt_dyn_cmp`). This comes before the static
                // `null` shortcut because the dynamic value itself may be
                // `null`; ordering a `null` raises `E042` with the run-time
                // kinds (N1-2).
                if left == Kind::Dynamic || right == Kind::Dynamic {
                    let op_code = match op.as_str() {
                        "==" => 0,
                        "!=" => 1,
                        "<" => 2,
                        "<=" => 3,
                        ">" => 4,
                        ">=" => 5,
                        other => {
                            return Err(unsupported(&format!("the comparison \"{}\"", other)))
                        }
                    };
                    self.load_tagged(code, data, lhs)?;
                    code.push(RDI);
                    code.push(RDX);
                    self.load_tagged(code, data, rhs)?;
                    code.mov_rr(R8, RDX);
                    code.mov_rr(RCX, RDI);
                    code.pop(RDX);
                    code.pop(RSI);
                    code.mov_imm32(RDI, op_code);
                    code.mov_imm32(R9, *line as i32);
                    code.call("rt_dyn_cmp");
                    // An order with no answer raises `E042` in the helper; the
                    // answer is only stored when no error is pending.
                    let raised = format!("dyn_cmp_ok_{}", self.next_site());
                    code.mov_data_address(RCX, self.error_identity);
                    code.load_ptr(R11, RCX);
                    code.test_rr(R11, R11);
                    code.jcc(CC_E, &raised);
                    code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    code.label(&raised);
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                // Ordering a static `null` has no answer: the interpreter's
                // `E042`, then the jump to the handler.
                if ordered && (left == Kind::Null || right == Kind::Null) {
                    let message = format!(
                        "E042 လိုင်း {} တွင် {} နှင့် {} ကို \"{}\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
                        line,
                        left.mm_name(),
                        right.mm_name(),
                        op
                    );
                    let message = data.intern(&message);
                    code.mov_data_address(RAX, message);
                    let identity = data.intern("E042");
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    return Ok(());
                }
                // A `null` is equal to a `null` and to nothing else, and its
                // word is zero -- the word a float `0.0` keeps too -- so the
                // answer comes from the kinds instead of a word comparison.
                let nulls = u32::from(left == Kind::Null) + u32::from(right == Kind::Null);
                if nulls > 0 {
                    let answer = if nulls == 2 { op == "==" } else { op == "!=" };
                    code.mov_imm32_zero(RAX, u32::from(answer));
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                if left.is_collection() || right.is_collection() {
                    // Equality compares the printed forms: two collections are
                    // equal when they have the same kind, length and elements
                    // (in order). A collection against any other kind prints
                    // differently every time, so it is simply unequal.
                    if ordered {
                        // The interpreter evaluates both operands and then
                        // reports E042. Do the same, with its exact text (the
                        // kinds are settled here, and the line traveled in the
                        // instruction), then exit 1.
                        self.load(code, data, lhs);
                        code.push(RAX);
                        self.load(code, data, rhs);
                        code.pop(RAX);
                        let message = format!(
                            "E042 လိုင်း {} တွင် {} နှင့် {} ကို \"{}\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
                            line,
                            left.mm_name(),
                            right.mm_name(),
                            op
                        );
                        let offset = data.intern(&message);
                        code.mov_data_address(RAX, offset);
                        code.call("rt_panic_message");
                        code.ud2();
                        return Ok(());
                    }
                    if left.is_collection() && right.is_collection() {
                        self.load(code, data, lhs);
                        code.push(RAX);
                        self.load(code, data, rhs);
                        code.mov_rr(RDX, RAX);
                        code.pop(RAX);
                        code.call("rt_collection_eq");
                        if op == "!=" {
                            code.mov_imm32(RCX, 1);
                            code.xor_rr(RAX, RCX);
                        }
                    } else {
                        code.mov_imm32_zero(RAX, u32::from(op == "!="));
                    }
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                if left == Kind::Object || right == Kind::Object {
                    if ordered {
                        // Both operands run first, then the interpreter's
                        // `E042` with the settled kind names, caught by a
                        // clause for `E042` like any other run-time error.
                        self.load(code, data, lhs);
                        code.push(RAX);
                        self.load(code, data, rhs);
                        code.pop(RAX);
                        let message = format!(
                            "E042 လိုင်း {} တွင် {} နှင့် {} ကို \"{}\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
                            line,
                            left.mm_name(),
                            right.mm_name(),
                            op
                        );
                        let offset = data.intern(&message);
                        code.mov_data_address(RAX, offset);
                        let identity = data.intern("E042");
                        code.mov_data_address(RCX, identity);
                        code.call("rt_raise_panic");
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                        return Ok(());
                    }
                    if left == Kind::Object && right == Kind::Object {
                        // Two objects compare by their printed forms, the
                        // interpreter's structural equality.
                        self.load(code, data, lhs);
                        code.push(RAX);
                        self.load(code, data, rhs);
                        code.mov_rr(RSI, RAX);
                        code.pop(RDI);
                        code.call("rt_obj_eq");
                        if op == "!=" {
                            code.mov_imm32(RCX, 1);
                            code.xor_rr(RAX, RCX);
                        }
                    } else {
                        // An object against another kind: both operands run,
                        // and the printed forms differ by kind.
                        self.load(code, data, lhs);
                        code.push(RAX);
                        self.load(code, data, rhs);
                        code.pop(RAX);
                        code.mov_imm32_zero(RAX, u32::from(op == "!="));
                    }
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                if ordered && (left == Kind::Bool || right == Kind::Bool) {
                    // Both operands run first, then the value model's `E042`
                    // with the settled kind names, caught by a clause for E042.
                    self.load(code, data, lhs);
                    code.push(RAX);
                    self.load(code, data, rhs);
                    code.pop(RAX);
                    let message = format!(
                        "E042 လိုင်း {} တွင် {} နှင့် {} ကို \"{}\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
                        line,
                        left.mm_name(),
                        right.mm_name(),
                        op
                    );
                    let offset = data.intern(&message);
                    code.mov_data_address(RAX, offset);
                    let identity = data.intern("E042");
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    return Ok(());
                }
                // Two settled values of different kinds, neither a pair of
                // numbers: equality is false (true for `!=`), since their
                // printed forms always differ, and ordering raises the value
                // model's E042 with both kind names, catchable by a clause.
                if left != right && !(left.is_number() && right.is_number()) {
                    self.load(code, data, lhs);
                    code.push(RAX);
                    self.load(code, data, rhs);
                    code.pop(RAX);
                    if ordered {
                        let message = format!(
                            "E042 လိုင်း {} တွင် {} နှင့် {} ကို \"{}\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
                            line,
                            left.mm_name(),
                            right.mm_name(),
                            op
                        );
                        self.raise_static(code, data, "E042", &message);
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                        return Ok(());
                    }
                    code.mov_imm32_zero(RAX, u32::from(op == "!="));
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                if left == Kind::Str && right == Kind::Str {
                    // Two strings compare byte-wise; `rt_cmp_str` answers -1,
                    // 0 or 1, which the comparison's condition code reads
                    // against zero.
                    self.load(code, data, lhs);
                    code.push(RAX);
                    self.load(code, data, rhs);
                    code.mov_rr(RCX, RAX);
                    code.pop(RAX);
                    code.call("rt_cmp_str");
                    code.cmp_imm8(RAX, 0);
                    code.setcc(cc);
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                let mixed_numbers = left != right && left.is_number() && right.is_number();
                if !ordered && mixed_numbers {
                    // `==` is the interpreter's structural comparison, where
                    // an int and a float are never equal (their printed forms
                    // always differ).
                    code.mov_imm32_zero(RAX, u32::from(op == "!="));
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                if left == Kind::Float || right == Kind::Float {
                    if ordered {
                        self.load_number(code, data, lhs, XMM0)?;
                        self.load_number(code, data, rhs, XMM1)?;
                        let site = self.next_site();
                        let unordered = format!("fcmp_nan_{site}");
                        let done = format!("fcmp_done_{site}");
                        code.ucomisd(XMM0, XMM1);
                        code.jcc(CC_P, &unordered);
                        code.setcc(float_cc(op));
                        code.jmp(&done);
                        code.label(&unordered);
                        // Every ordering is false when a NaN is involved.
                        code.mov_imm32_zero(RAX, 0);
                        code.label(&done);
                    } else {
                        self.load(code, data, lhs);
                        code.push(RAX);
                        self.load(code, data, rhs);
                        code.mov_rr(RCX, RAX);
                        code.pop(RAX);
                        self.float_equality(code, op);
                    }
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                self.load(code, data, lhs);
                code.push(RAX);
                self.load(code, data, rhs);
                code.mov_rr(RCX, RAX);
                code.pop(RAX);
                code.cmp_rr(RAX, RCX);
                code.setcc(cc);
                self.store(code, &Operand::Temp(*dest));
            }
            // `<value> သည် <type>`: a settled value's kind decides the answer
            // here, and a dynamic value's tag (the first word of its pair)
            // decides it at run time.
            MirInst::IsType { dest, value, ty } => {
                // A named type is an object whose class name matches. A
                // dynamic value is the `{tag, word}` pair; a static value's
                // kind is known here. This is the check an enum variant
                // pattern uses before reading its `variant` field.
                if let crate::types::Type::Named(class_name) = ty {
                    let class = data.intern(class_name);
                    match self.kind(value)? {
                        Kind::Object => {
                            self.load(code, data, value);
                            code.mov_rr(RDI, RAX);
                            code.call("rt_obj_class");
                            code.mov_data_address(RCX, class);
                            code.call("rt_cmp_str");
                            code.test_rr(RAX, RAX);
                            code.setcc(CC_E);
                        }
                        Kind::Dynamic => {
                            let site = self.next_site();
                            let no = format!("istype_obj_no{site}");
                            let done = format!("istype_obj_done{site}");
                            self.load(code, data, value);
                            code.mov_rr(R11, RAX);
                            code.load_ptr_disp32(RCX, R11, 0);
                            code.cmp_imm32(RCX, TAG_OBJECT as i32);
                            code.jcc(CC_NE, &no);
                            code.load_ptr_disp32(RAX, R11, 8);
                            code.mov_rr(RDI, RAX);
                            code.call("rt_obj_class");
                            code.mov_data_address(RCX, class);
                            code.call("rt_cmp_str");
                            code.test_rr(RAX, RAX);
                            code.setcc(CC_E);
                            code.jmp(&done);
                            code.label(&no);
                            code.mov_imm32_zero(RAX, 0);
                            code.label(&done);
                        }
                        _ => code.mov_imm32_zero(RAX, 0),
                    }
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                let expected = match ty {
                    crate::types::Type::Int | crate::types::Type::Uint => Kind::Int,
                    crate::types::Type::Float => Kind::Float,
                    crate::types::Type::Bool => Kind::Bool,
                    crate::types::Type::Str => Kind::Str,
                    crate::types::Type::List(_) => Kind::List,
                    crate::types::Type::Tuple(_) => Kind::Tuple,
                    crate::types::Type::Set(_) => Kind::Set,
                    crate::types::Type::Dict(_, _) => Kind::Dict,
                    crate::types::Type::Object => Kind::Object,
                    crate::types::Type::Null => Kind::Null,
                    crate::types::Type::Func(_, _) => Kind::Fn,
                    other => {
                        return Err(unsupported(&format!(
                            "the type test \"{}\"",
                            other.name_en()
                        )))
                    }
                };
                match self.kind(value)? {
                    Kind::Dynamic => {
                        self.load(code, data, value);
                        code.load_ptr_disp32(RAX, RAX, 0);
                        code.cmp_imm32(RAX, expected.tag() as i32);
                        code.setcc(CC_E);
                    }
                    kind => {
                        let answer = i32::from(kind == expected);
                        code.mov_imm32(RAX, answer);
                    }
                }
                self.store(code, &Operand::Temp(*dest));
            }
            // `<value> သည် ကိန်း`: an int or a float, or text that reads as
            // a number; a dynamic value's tag decides which test applies.
            MirInst::IsNumber { dest, value } => {
                match self.kind(value)? {
                    Kind::Int | Kind::Float => code.mov_imm32(RAX, 1),
                    Kind::Str => {
                        self.load(code, data, value);
                        code.call("rt_is_num_text");
                    }
                    Kind::Dynamic => {
                        let site = self.next_site();
                        let text = format!("isnum_text_{site}");
                        let yes = format!("isnum_yes_{site}");
                        let done = format!("isnum_done_{site}");
                        self.load_pair(code, data, value)?;
                        code.cmp_imm32(R9, TAG_INT as i32);
                        code.jcc(CC_E, &yes);
                        code.cmp_imm32(R9, TAG_FLOAT as i32);
                        code.jcc(CC_E, &yes);
                        code.cmp_imm32(R9, TAG_STR as i32);
                        code.jcc(CC_E, &text);
                        code.mov_imm32_zero(RAX, 0);
                        code.jmp(&done);
                        code.label(&text);
                        code.mov_rr(RAX, R10);
                        code.call("rt_is_num_text");
                        code.jmp(&done);
                        code.label(&yes);
                        code.mov_imm32(RAX, 1);
                        code.label(&done);
                    }
                    _ => code.mov_imm32_zero(RAX, 0),
                }
                self.store(code, &Operand::Temp(*dest));
            }
            MirInst::Not {
                dest,
                value,
                line,
                target,
            } => {
                // Only a bool can be negated. A settled non-bool raises the
                // value model's `E043` at run time with the operator's line
                // and the kind name; an operand whose kind is only known at
                // run time is checked by its tag first.
                match self.kind(value)? {
                    Kind::Bool => {
                        self.load(code, data, value);
                        code.mov_imm32(RCX, 1);
                        code.xor_rr(RAX, RCX);
                        self.store(code, &Operand::Temp(*dest));
                    }
                    Kind::Dynamic => {
                        let ok = format!("not_bool_{}", self.next_site());
                        self.load(code, data, value);
                        code.mov_rr(R11, RAX);
                        code.load_ptr_disp32(R9, R11, 0);
                        code.load_ptr_disp32(R10, R11, 8);
                        code.cmp_imm32(R9, TAG_BOOL as i32);
                        code.jcc(CC_E, &ok);
                        code.mov_rr(RDI, R9);
                        code.mov_imm32(RSI, *line as i32);
                        code.call("rt_dyn_condition_err");
                        code.mov_imm32_zero(RAX, 0);
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                        code.label(&ok);
                        code.mov_rr(RAX, R10);
                        code.mov_imm32(RCX, 1);
                        code.xor_rr(RAX, RCX);
                        self.store(code, &Operand::Temp(*dest));
                    }
                    kind => {
                        let message = format!(
                            "E043 လိုင်း {} တွင် {} တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။",
                            line,
                            kind.mm_name()
                        );
                        self.raise_static(code, data, "E043", &message);
                        code.mov_imm32_zero(RAX, 0);
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    }
                }
            }
            MirInst::Neg {
                dest,
                value,
                line,
                target,
            } => {
                // Only a number can be negated. A settled non-number raises
                // the value model's `E040` at run time with the operator's
                // line and the kind name; an operand whose kind is only known
                // at run time is checked by its tag first.
                match self.kind(value)? {
                    Kind::Dynamic => {
                        self.load_pair(code, data, value)?;
                        code.mov_rr(RDI, R9);
                        code.mov_rr(RSI, R10);
                        code.mov_imm32(RDX, *line as i32);
                        code.call("rt_dyn_neg");
                        let raised = format!("neg_ok_{}", self.next_site());
                        code.mov_data_address(RCX, self.error_identity);
                        code.load_ptr(R11, RCX);
                        code.test_rr(R11, R11);
                        code.jcc(CC_E, &raised);
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                        code.label(&raised);
                        self.store(code, &Operand::Temp(*dest));
                    }
                    Kind::Float => {
                        // Flip the sign bit: `-0.0` has to stay a float.
                        self.load(code, data, value);
                        code.mov_imm64(RCX, 0x8000_0000_0000_0000);
                        code.xor_rr(RAX, RCX);
                        self.store(code, &Operand::Temp(*dest));
                    }
                    kind if kind.is_number() => {
                        self.load(code, data, value);
                        code.neg(RAX);
                        self.store(code, &Operand::Temp(*dest));
                    }
                    kind => {
                        let message = format!(
                            "E040 လိုင်း {} တွင် {} ကို နှတ်၍မရပါ။",
                            line,
                            kind.mm_name()
                        );
                        self.raise_static(code, data, "E040", &message);
                        code.mov_imm32_zero(RAX, 0);
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    }
                }
            }
            MirInst::StoreVar {
                var,
                op: None,
                value,
                ..
            } => {
                if self.var_kinds.get(var) == Some(&Kind::Dynamic) {
                    let value_kind = self.kind(value)?;
                    self.load(code, data, value);
                    self.store_typed(code, &Operand::Var(*var), value_kind);
                } else {
                    self.load(code, data, value);
                    self.store(code, &Operand::Var(*var));
                }
            }
            MirInst::StoreVar {
                var,
                op: Some(op),
                value,
                line,
                target,
            } => {
                let held = self.var_kinds[var];
                if self.kind(value)? == Kind::Dynamic {
                    // A dynamic right-hand side: its tag decides whether the
                    // arithmetic can run in the binding's own kind; any other
                    // tag raises the value model's `E040` with the line.
                    let site = self.next_site();
                    let fail = format!("compound_fail_{site}");
                    let done = format!("compound_done_{site}");
                    let op_code = match op {
                        '+' => 0,
                        '-' => 1,
                        '*' => 2,
                        '%' => 4,
                        other => {
                            return Err(unsupported(&format!("the operator '{}='", other)))
                        }
                    };
                    self.load_pair(code, data, value)?;
                    if held == Kind::Float {
                        let from_int = format!("compound_fint_{site}");
                        let from_float = format!("compound_ffloat_{site}");
                        let have = format!("compound_fhave_{site}");
                        code.cmp_imm32(R9, TAG_INT as i32);
                        code.jcc(CC_E, &from_int);
                        code.cmp_imm32(R9, TAG_FLOAT as i32);
                        code.jcc(CC_E, &from_float);
                        code.jmp(&fail);
                        code.label(&from_int);
                        code.cvtsi2sd(XMM1, R10);
                        code.jmp(&have);
                        code.label(&from_float);
                        code.movq_xmm_gpr(XMM1, R10);
                        code.label(&have);
                        code.load(RAX, self.var_slots[var]);
                        code.movq_xmm_gpr(XMM0, RAX);
                        match op {
                            '+' => code.addsd(XMM0, XMM1),
                            '-' => code.subsd(XMM0, XMM1),
                            '*' => code.mulsd(XMM0, XMM1),
                            '%' => {
                                code.movq_gpr_xmm(RAX, XMM0);
                                code.movq_gpr_xmm(RCX, XMM1);
                                code.call("rt_rem_float");
                                self.store(code, &Operand::Var(*var));
                                code.jmp(&done);
                            }
                            other => {
                                return Err(unsupported(&format!(
                                    "the operator '{}='",
                                    other
                                )))
                            }
                        }
                        code.movq_gpr_xmm(RAX, XMM0);
                        self.store(code, &Operand::Var(*var));
                        code.jmp(&done);
                    } else {
                        code.cmp_imm32(R9, TAG_INT as i32);
                        code.jcc(CC_NE, &fail);
                        code.mov_rr(RCX, R10);
                        code.load(RAX, self.var_slots[var]);
                        match op {
                            '+' => code.add_rr(RAX, RCX),
                            '-' => code.sub_rr(RAX, RCX),
                            '*' => code.imul_rr(RAX, RCX),
                            '%' => self.remainder(code, true),
                            other => {
                                return Err(unsupported(&format!(
                                    "the operator '{}='",
                                    other
                                )))
                            }
                        }
                        self.store(code, &Operand::Var(*var));
                        code.jmp(&done);
                    }
                    code.label(&fail);
                    // The tag compares jumped here before any call, so `r9`
                    // still holds the right-hand tag.
                    code.mov_imm32(RDI, held.tag() as i32);
                    code.mov_rr(RSI, R9);
                    code.mov_imm32(RDX, op_code as i32);
                    code.mov_imm32(RCX, *line as i32);
                    code.call("rt_dyn_e040");
                    let identity = data.intern("E040");
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.mov_imm32_zero(RAX, 0);
                    code.jmp(&format!("fn{}.bb{}", self.function, *target));
                    code.label(&done);
                    return Ok(());
                }
                if held == Kind::Float {
                    // `x += 1` on a float adds the int as a double.
                    self.load_number(code, data, value, XMM1)?;
                    code.load(RAX, self.var_slots[var]);
                    code.movq_xmm_gpr(XMM0, RAX);
                    match op {
                        '+' => code.addsd(XMM0, XMM1),
                        '-' => code.subsd(XMM0, XMM1),
                        '*' => code.mulsd(XMM0, XMM1),
                        '%' => {
                            code.movq_gpr_xmm(RAX, XMM0);
                            code.movq_gpr_xmm(RCX, XMM1);
                            code.call("rt_rem_float");
                            self.store(code, &Operand::Var(*var));
                            return Ok(());
                        }
                        other => return Err(unsupported(&format!("the operator '{}='", other))),
                    }
                    code.movq_gpr_xmm(RAX, XMM0);
                    self.store(code, &Operand::Var(*var));
                    return Ok(());
                }
                self.load(code, data, value);
                code.mov_rr(RCX, RAX);
                code.load(RAX, self.var_slots[var]);
                match op {
                    '+' => code.add_rr(RAX, RCX),
                    '-' => code.sub_rr(RAX, RCX),
                    '*' => code.imul_rr(RAX, RCX),
                    // A compound assignment has no `guard_zero` in front of
                    // it, so the remainder keeps its own check and exits with
                    // the interpreter's `E038` (without the line it has no
                    // span for here).
                    '%' => self.remainder(code, true),
                    other => return Err(unsupported(&format!("the operator '{}='", other))),
                }
                self.store(code, &Operand::Var(*var));
            }
            MirInst::Call { dest, name, args, line } => {
                // A user function wins over a builtin of the same name, as in
                // the interpreter; `analyze` has already refused a call to a
                // name that is neither.
                let result_kind = if let Some(callee) = self.callees.get(name).copied() {
                    let arity = self.param_kinds.get(callee).map_or(0, Vec::len);
                    if args.len() != arity {
                        // A class constructor or method called with the wrong
                        // count raises the value model's `E033` before a call is
                        // made; the following `CheckError` unwinds it.
                        let required = self.fn_required.get(callee).copied().unwrap_or(arity);
                        let message = crate::value::eng_arity_err(
                            name,
                            args.len(),
                            required,
                            arity,
                            *line,
                        );
                        self.raise_static(code, data, "E033", &message);
                    } else {
                        self.call(code, data, callee, args)?;
                    }
                    self.result_kinds.get(callee).copied().flatten()
                } else if let Some(builtin) = builtin(name) {
                    let dest_kind = self.kinds.get(dest).copied();
                    self.builtin_call(code, data, builtin, name, args, dest_kind, *line)?;
                    dest_kind
                } else {
                    return Err(unsupported(&format!("a function call to \"{}\"", name)));
                };
                self.store_typed(
                    code,
                    &Operand::Temp(*dest),
                    result_kind.unwrap_or_else(|| self.kinds.get(dest).copied().unwrap_or(Kind::Dynamic)),
                );
            }
            // `callee(args)` through a value: the value is the routine's own
            // address, and the call is the same marshalling a named call uses
            // with `call r10` instead of `call label`.
            MirInst::CallValue { dest, callee, args, line } => {
                let shape = self.fn_shape(callee)?;
                if args.len() < shape.required || args.len() > shape.arity {
                    // A count outside the routine's range raises the value
                    // model's `E033` before the arguments are evaluated; the
                    // following `CheckError` unwinds it.
                    let label = self.fn_label(callee).unwrap_or_else(|| "fn()".to_string());
                    let name = if label == "<fn>" { "fn()".to_string() } else { label };
                    let message = crate::value::eng_arity_err(
                        &name,
                        args.len(),
                        shape.required,
                        shape.arity,
                        *line,
                    );
                    self.raise_static(code, data, "E033", &message);
                    code.mov_imm32_zero(RAX, 0);
                } else {
                    let missing_name = if shape.result.is_none() {
                        let label = self.fn_label(callee).unwrap_or_else(|| "fn()".to_string());
                        Some(if label == "<fn>" { "fn()".to_string() } else { label })
                    } else {
                        None
                    };
                    self.load(code, data, callee);
                    if shape.captures > 0 {
                        // A capturing routine's value is a descriptor: `r11` holds
                        // it for the prologue and `[r11]` is the code. The
                        // descriptor is saved while the arguments are evaluated,
                        // because they may clobber `r11` themselves.
                        self.indirect_call_with_captures(code, data, args);
                    } else {
                        code.mov_rr(R10, RAX);
                        self.indirect_call(code, data, args);
                    }
                    if let Some(name) = missing_name {
                        // The routine ran and yielded nothing: the interpreter's
                        // `E114` names the routine and the call's line.
                        let message = crate::value::eng_no_return_err(&name, *line);
                        self.raise_static(code, data, "E114", &message);
                    }
                }
                self.store_typed(
                    code,
                    &Operand::Temp(*dest),
                    shape.result.unwrap_or_else(|| {
                        self.kinds.get(dest).copied().unwrap_or(Kind::Dynamic)
                    }),
                );
            }
            // A zero divisor: the interpreter's arithmetic code, chosen by the
            // operand kinds. It unwinds like a raise -- the identity slot holds
            // the code, the payload the exact message with the operator's line
            // -- but it has no prefix, because a panic is not a named raise.
            MirInst::GuardZero {
                lhs,
                rhs,
                op,
                line,
                target,
            } => {
                let left = self.kind(lhs)?;
                let right = self.kind(rhs)?;
                if !matches!(left, Kind::Int | Kind::Float)
                    || !matches!(right, Kind::Int | Kind::Float)
                {
                    // Nothing numeric to divide: the `binary` that follows
                    // raises the interpreter's `E040` at run time.
                    return Ok(());
                }
                let both_int = left == Kind::Int && right == Kind::Int;
                let (name, text) = match (op, both_int) {
                    ('/', true) => ("E036", format!("E036 လိုင်း {} တွင် သုညဖြင့် စား၍မရပါ။", line)),
                    ('/', false) => ("E037", format!("E037 လိုင်း {} တွင် သုညဖြင့် စား၍မရပါ။", line)),
                    (_, true) => (
                        "E038",
                        format!("E038 လိုင်း {} တွင် သုညဖြင့် ကြွင်းကိန်းရှာ၍မရပါ။", line),
                    ),
                    (_, false) => (
                        "E039",
                        format!("E039 လိုင်း {} တွင် သုညဖြင့် ကြွင်းကိန်းရှာ၍မရပါ။", line),
                    ),
                };
                let site = self.next_site();
                let nonzero = format!("guard_nz_{site}");
                self.load(code, data, rhs);
                if right == Kind::Float {
                    // A NaN divisor is not zero: parity is set, so it is
                    // skipped before the equality test is read.
                    code.movq_xmm_gpr(XMM0, RAX);
                    code.xorpd(XMM1, XMM1);
                    code.ucomisd(XMM0, XMM1);
                    code.jcc(CC_P, &nonzero);
                    code.jcc(CC_NE, &nonzero);
                } else {
                    code.test_rr(RAX, RAX);
                    code.jcc(CC_NE, &nonzero);
                }
                let identity = data.intern(name);
                code.mov_data_address(RAX, identity);
                self.store_error(code, self.error_identity);
                code.mov_imm32_zero(RAX, 0);
                self.store_error(code, self.error_prefix);
                let message = data.intern(&text);
                code.mov_data_address(RAX, message);
                self.store_error(code, self.error_payload);
                code.jmp(&format!("fn{}.bb{}", self.function, *target));
                code.label(&nonzero);
            }
            MirInst::SetError {
                identity,
                prefix,
                value,
            } => {
                // The message first: the value model displays any value, so
                // text, numbers, collections and objects all format like
                // `str` before the raise is stored.
                self.to_str(code, data, value)?;
                self.store_error(code, self.error_payload);
                let prefix = data.intern(prefix);
                code.mov_data_address(RAX, prefix);
                self.store_error(code, self.error_prefix);
                let identity = data.intern(identity);
                code.mov_data_address(RAX, identity);
                self.store_error(code, self.error_identity);
            }
            // A panic whose sentence the build wrote: the pending error is
            // `identity` with `message`, the shape a runtime routine leaves, so
            // a clause for that code takes it.
            MirInst::Panic { identity, message } => {
                let message = data.intern(message);
                code.mov_data_address(RAX, message);
                let identity = data.intern(identity);
                code.mov_data_address(RCX, identity);
                code.call("rt_raise_panic");
            }
            // `<name> :<type> = <value>`: the declaration's type rule runs
            // where the value was stored. A settled kind is decided here; a
            // dynamic value's tag is read at run time. A mismatch calls the
            // runtime's sentence builder, which raises the interpreter's
            // `E103` with the value's kind name, and then unwinds to `target`.
            MirInst::EngDeclCheck {
                var,
                name,
                type_name,
                line,
                target,
            } => {
                // A callable is accepted under any type, as the value model
                // does: the annotation describes the value it returns.
                let accepted: &[u64] = match type_name.as_str() {
                    "int" | "float" => &[TAG_INT, TAG_FLOAT, TAG_FUNCTION],
                    "str" => &[TAG_STR, TAG_FUNCTION],
                    "bool" => &[TAG_BOOL, TAG_FUNCTION],
                    other => {
                        return Err(unsupported(&format!(
                            "the declared type \"{}\"",
                            other
                        )))
                    }
                };
                let kind = self.var_kinds.get(var).copied().ok_or_else(|| {
                    unsupported(&format!("the declared binding {}", var))
                })?;
                let slot = self.var_slots.get(var).copied().ok_or_else(|| {
                    unsupported(&format!("the declared binding {}", var))
                })?;
                let site = self.next_site();
                let ok = format!("decl_ok_{site}");
                let dynamic = kind == Kind::Dynamic;
                if dynamic {
                    // The pair's first word is the tag the runtime stored.
                    code.load(RAX, slot);
                    code.load_ptr_disp32(RAX, RAX, 0);
                    for tag in accepted {
                        code.cmp_imm32(RAX, *tag as i32);
                        code.jcc(CC_E, &ok);
                    }
                    code.mov_rr(RDI, RAX);
                } else {
                    let tag = kind_tag(kind).ok_or_else(|| {
                        unsupported(&format!("the value of `{}`", name))
                    })?;
                    if accepted.contains(&tag) {
                        return Ok(());
                    }
                    code.mov_imm32(RDI, tag as i32);
                }
                let interned = data.intern(name);
                code.mov_data_address(RSI, interned);
                let interned = data.intern(type_name);
                code.mov_data_address(RDX, interned);
                let interned = data.intern(crate::value::eng_type_expectation(type_name));
                code.mov_data_address(RCX, interned);
                code.mov_imm32(R8, *line as i32);
                code.call("rt_dyn_decl_err");
                code.jmp(&format!("fn{}.bb{}", self.function, *target));
                if dynamic {
                    code.label(&ok);
                }
            }
            // A catch filter: `E178` takes every raise, any other name only
            // the raise whose identity is exactly that text. The identities
            // are interned, so equal text is the same pointer.
            MirInst::ErrorMatches { dest, identity } => {
                if identity == "E178" {
                    // `E178` selects a raise, never a run-time panic: only a
                    // raise leaves a prefix behind.
                    self.load_error(code, self.error_prefix);
                    code.test_rr(RAX, RAX);
                    code.setcc(CC_NE);
                } else {
                    self.load_error(code, self.error_identity);
                    let name = data.intern(identity);
                    code.mov_data_address(RCX, name);
                    code.cmp_rr(RAX, RCX);
                    code.setcc(CC_E);
                }
                self.store(code, &Operand::Temp(*dest));
            }
            // What a catch clause binds: a raise's message, or -- for a
            // run-time panic, which has no prefix -- its code (`E036`).
            MirInst::BindError { var } => {
                let site = self.next_site();
                let panic = format!("bind_code_{site}");
                let done = format!("bind_done_{site}");
                self.load_error(code, self.error_prefix);
                code.test_rr(RAX, RAX);
                code.jcc(CC_E, &panic);
                self.load_error(code, self.error_payload);
                code.jmp(&done);
                code.label(&panic);
                self.load_error(code, self.error_identity);
                code.label(&done);
                self.store(code, &Operand::Var(*var));
            }
            // The clause has taken the error; the next check must not think it
            // is still pending. The identity is the flag a check reads.
            MirInst::ClearError => {
                code.mov_imm32_zero(RAX, 0);
                self.store_error(code, self.error_identity);
                self.store_error(code, self.error_prefix);
            }
            // A call that raised: unwind the way a raise written here does. The
            // identity slot is non-zero for a raise and for a run-time panic
            // alike, so both are caught by the same check.
            MirInst::CheckError { target } => {
                self.load_error(code, self.error_identity);
                code.test_rr(RAX, RAX);
                code.jcc(CC_NE, &format!("fn{}.bb{}", self.function, *target));
            }
            // The value was computed for its effect; nothing to emit.
            MirInst::Eval(_) => {}
            MirInst::Print(value) => {
                let kind = self.kind(value)?;
                self.load(code, data, value);
                match kind {
                    Kind::Int => code.call("rt_print_int"),
                    Kind::Float => code.call("rt_print_float"),
                    Kind::Bool => code.call("rt_print_bool"),
                    Kind::Str => code.call("rt_print_str"),
                    // A function value prints the label `analyze` settled: a
                    // named function's name, or `<fn>` for a lambda. A value
                    // that may hold two routines never reaches here.
                    Kind::Fn => {
                        let label = self
                            .fn_label(value)
                            .ok_or_else(|| unsupported("printing a function value"))?;
                        let text = data.intern(&label);
                        code.mov_data_address(RAX, text);
                        code.call("rt_print_str");
                    }
                    // A `null` has no payload to write; its sentence is the
                    // interned text `str` already answers for it.
                    Kind::Null => {
                        let text = data.intern("null");
                        code.mov_data_address(RAX, text);
                        code.call("rt_print_str");
                    }
                    Kind::Object => {
                        code.mov_rr(RDI, RAX);
                        code.call("rt_obj_print");
                    }
                    Kind::List | Kind::Tuple | Kind::Set | Kind::Dict => {
                        // The collection printer writes the `repr` form; the
                        // top-level `print` adds the statement newline.
                        code.mov_imm32_zero(RDI, kind.tag() as u32);
                        code.call("rt_print_collection");
                        code.call("rt_write_newline");
                    }
                    // A dynamic read holds the address of the element's own
                    // `{ tag, word }` pair, so the display dispatches on the
                    // tag the collection stored.
                    Kind::Dynamic => {
                        code.mov_rr(R11, RAX);
                        code.load_ptr_disp32(RDI, R11, 0);
                        code.load_ptr_disp32(RAX, R11, 8);
                        code.call("rt_print_dynamic");
                    }
                }
            }
            // `obj.field`: the runtime walks the object's fields by name and
            // answers a `{tag, word}` pair (`E082`/`E083` when it cannot).
            MirInst::Field {
                dest,
                base,
                field,
                line,
                missing,
            } => {
                let name = data.intern(field);
                match self.kind(base)? {
                    Kind::Object => {
                        self.load(code, data, base);
                        code.mov_imm32(RSI, TAG_OBJECT as i32);
                    }
                    // A dynamic value is the pair itself, so its tag and word
                    // come out of the pair.
                    Kind::Dynamic => {
                        self.load(code, data, base);
                        code.mov_rr(R11, RAX);
                        code.load_ptr_disp32(RSI, R11, 0);
                        code.load_ptr_disp32(RAX, R11, 8);
                    }
                    // Any other value is not an object: the runtime raises the
                    // interpreter's `E083`, naming the kind the tag says, so a
                    // program that reads a field off a number fails the same
                    // way it does when interpreted.
                    kind => {
                        self.load(code, data, base);
                        code.mov_imm32(RSI, kind.tag() as i32);
                    }
                }
                code.mov_data_address(RCX, name);
                code.mov_imm32(RDX, *line as i32);
                match missing {
                    // `{အတု <field>}`: a field that is not set yet raises the
                    // value model's `E059`, whose sentence was built at compile
                    // time with the literal's line. `r8` carries it.
                    Some(message) => {
                        let sentence = data.intern(message);
                        code.mov_data_address(R8, sentence);
                        code.call("rt_obj_get_self");
                    }
                    None => code.call("rt_obj_get"),
                }
                // A field whose kind is settled is that value, not the pair it
                // arrived as: take its word. A dynamic field keeps the pair, so
                // its tag travels with it.
                if matches!(self.kinds.get(dest), Some(kind) if *kind != Kind::Dynamic) {
                    code.load_ptr_disp32(RAX, RAX, 8);
                }
                self.store(code, &Operand::Temp(*dest));
            }
            // The class constructor's own object, before its body fills it.
            MirInst::NewObject { dest, class, .. } => {
                let name = data.intern(class);
                code.mov_data_address(RDI, name);
                code.call("rt_obj_new");
                self.store(code, &Operand::Temp(*dest));
            }
            // `self.field = value`: the runtime finds (or appends) the field.
            MirInst::StoreField {
                base,
                field,
                value,
                line,
            } => {
                let name = data.intern(field);
                match self.kind(base)? {
                    Kind::Dynamic => {
                    // The receiver is a tagged pair: its tag says whether it is
                    // an object, and its word is the object pointer.
                    self.load(code, data, base);
                    code.mov_rr(R11, RAX);
                    code.load_ptr_disp32(RDI, R11, 0);
                    code.load_ptr_disp32(RSI, R11, 8);
                    code.mov_data_address(RDX, name);
                    self.load(code, data, value);
                    match self.kind(value)? {
                        Kind::Dynamic => {
                            code.mov_rr(R11, RAX);
                            code.load_ptr_disp32(RCX, R11, 0);
                            code.load_ptr_disp32(R8, R11, 8);
                        }
                        kind => {
                            code.mov_rr(R8, RAX);
                            code.mov_imm32(RCX, kind.tag() as i32);
                        }
                    }
                    code.mov_imm32(R9, *line as i32);
                    code.call("rt_obj_set_dyn");
                    }
                    Kind::Object => {
                    self.load(code, data, base);
                    code.push(RAX);
                    code.push(RAX);
                    self.load(code, data, value);
                    match self.kind(value)? {
                        Kind::Dynamic => {
                            code.mov_rr(R11, RAX);
                            code.load_ptr_disp32(RCX, R11, 8);
                            code.load_ptr_disp32(RDX, R11, 0);
                        }
                        kind => {
                            code.mov_rr(RCX, RAX);
                            code.mov_imm32(RDX, kind.tag() as i32);
                        }
                    }
                    code.mov_data_address(RSI, name);
                    code.pop(RDI);
                    code.pop(RDI);
                    code.call("rt_obj_set");
                    }
                    // A settled non-object raises the interpreter's E083 with
                    // the store's line; the pending error unwinds like any other.
                    kind => {
                        code.mov_imm32(RAX, kind.tag() as i32);
                        code.mov_imm32(RDX, *line as i32);
                        code.call("rt_obj_not_object");
                    }
                }
            }
            MirInst::ToStr { dest, value } => {
                self.to_str(code, data, value)?;
                self.store(code, &Operand::Temp(*dest));
            }
            MirInst::List { dest, items } => {
                self.sequence(code, data, *dest, Kind::List, items)?;
            }
            MirInst::Tuple { dest, items } => {
                self.sequence(code, data, *dest, Kind::Tuple, items)?;
            }
            MirInst::Set { dest, items } => {
                if items.iter().all(|item| matches!(item, Operand::Const(_))) {
                    let unique = dedup_set(items)?;
                    self.sequence(code, data, *dest, Kind::Set, &unique)?;
                } else {
                    self.runtime_set(code, data, *dest, items)?;
                }
            }
            MirInst::Dict {
                dest,
                pairs,
                line,
                target,
            } => {
                // A key that is not settled as text raises the canonical
                // `E185` with the literal's line; the dict is not built, and
                // the raise leaves through the handler the literal sits in.
                for (key, _) in pairs {
                    let kind = self.kind(key)?;
                    if kind != Kind::Str {
                        let message =
                            crate::value::dict_key_not_text_err(*line, kind.mm_name());
                        let message = data.intern(&message);
                        code.mov_data_address(RAX, message);
                        let identity = data.intern("E185");
                        code.mov_data_address(RCX, identity);
                        code.call("rt_raise_panic");
                        code.jmp(&format!("fn{}.bb{}", self.function, *target));
                        return Ok(());
                    }
                }
                if pairs
                    .iter()
                    .all(|(key, _)| matches!(key, Operand::Const(Const::Str(_))))
                {
                    let unique = dedup_dict(pairs)?;
                    self.dictionary(code, data, *dest, &unique)?;
                } else {
                    self.runtime_dict(code, data, *dest, pairs)?;
                }
            }
            MirInst::Index {
                dest,
                base,
                indices,
                line,
            } => {
                let base_kind = self.kind(base)?;
                // A settled value that cannot be indexed (an object, a
                // number, a bool, null) is the value model's E051 at run time,
                // with the statement's line.
                if !matches!(
                    base_kind,
                    Kind::List
                        | Kind::Tuple
                        | Kind::Set
                        | Kind::Dict
                        | Kind::Str
                        | Kind::Dynamic
                ) {
                    let message = format!(
                        "E051 လိုင်း {} တွင် {} ကို အညွှန်း ယူ၍မရပါ။",
                        line,
                        base_kind.mm_name()
                    );
                    self.raise_static(code, data, "E051", &message);
                    code.mov_imm32_zero(RAX, 0);
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                let index = indices
                    .first()
                    .ok_or_else(|| unsupported("an index with no part"))?;
                let index_kind = self.kind(index)?;
                let allow_str = base_kind == Kind::Dict || base_kind == Kind::Dynamic;
                if base_kind != Kind::Dict
                    && self.index_kind_refused(code, data, index, *line, allow_str)?
                {
                    code.mov_imm32_zero(RAX, 0);
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                // A base whose tag is only known at run time: the runtime
                // checks whether it is a dict or a sequence and reads the
                // element with its stored tag.
                let index_skip = format!("index_skip_{}", self.next_site());
                if base_kind == Kind::Dynamic {
                    self.load(code, data, base);
                    code.mov_rr(RDI, RAX);
                    if index_kind == Kind::Str {
                        self.load(code, data, index);
                        code.mov_rr(RSI, RAX);
                        code.mov_imm32(RDX, index_kind.tag() as i32);
                    } else {
                        self.load_int_index(code, data, index, *line, Some(&index_skip))?;
                        code.mov_rr(RSI, RAX);
                        code.mov_imm32(RDX, TAG_INT as i32);
                    }
                    code.mov_imm32(RCX, *line as i32);
                    code.call("rt_dyn_index");
                    self.store(code, &Operand::Temp(*dest));
                    code.label(&index_skip);
                    return Ok(());
                }
                // Evaluate the base, then the index, left to right.
                self.load(code, data, base);
                // A text read walks its clusters: the runtime builds the list
                // of them, and the read below is an ordinary list read (so an
                // out-of-range index is the interpreter's `E049` too).
                if base_kind == Kind::Str {
                    code.call("rt_clusters_list");
                }
                code.mov_rr(R11, RAX);
                // `r8` carries the source line for the E049/E053 text.
                // A dynamic read keeps the element's `{ tag, word }` address,
                // so the tag it was stored with reaches every later use; any
                // other read takes the word alone.
                let dynamic = self.kind(&Operand::Temp(*dest))? == Kind::Dynamic;
                if base_kind == Kind::Dict {
                    self.load(code, data, index);
                    if index_kind == Kind::Dynamic {
                        code.mov_rr(R10, RAX);
                        code.load_ptr_disp32(RSI, R10, 0);
                        code.load_ptr_disp32(RDX, R10, 8);
                    } else {
                        code.mov_rr(RDX, RAX);
                        code.mov_imm32(RSI, index_kind.tag() as i32);
                    }
                    code.mov_rr(RAX, R11);
                    code.mov_imm32(R8, *line as i32);
                    code.call(if dynamic {
                        "rt_index_dict_ref"
                    } else {
                        "rt_index_dict"
                    });
                } else {
                    self.load_int_index(code, data, index, *line, Some(&index_skip))?;
                    code.mov_rr(RCX, RAX);
                    code.mov_rr(RAX, R11);
                    code.mov_imm32(R8, *line as i32);
                    code.call(if dynamic {
                        "rt_index_seq_ref"
                    } else {
                        "rt_index_seq"
                    });
                }
                self.store(code, &Operand::Temp(*dest));
                code.label(&index_skip);
            }
            MirInst::LibCall {
                dest,
                lib,
                func,
                args,
                line,
            } => {
                // A compiled library function: its arguments travel in the
                // calling-convention registers exactly as a named call's do,
                // and `တန်ဖိုး` of a text asks the cluster engine for the
                // pieces to choose from, so a Myanmar syllable is one pick.
                let Some(canonical) = crate::stdlib::resolve_library(lib, &self.libraries) else {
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
                // macOS reaches the system with syscalls only, so the
                // libraries that need the file or socket layer are refused
                // until that layer has a Darwin implementation.
                if self.target == Target::MacX86_64
                    && matches!(canonical, "file" | "request" | "server")
                {
                    return Err(unsupported(&format!(
                        "the `{canonical}` library on macOS"
                    )));
                }
                // `server.reply` and `server.redirect` take one optional
                // trailing argument, as they do when interpreted.
                let optional = crate::stdlib::native_library_optional_last(canonical, func);
                if args.len() != arity && !(optional && args.len() == arity + 1) {
                    return Err(unsupported(&format!(
                        "a library call to \"{func}\" with {} argument(s)",
                        args.len()
                    )));
                }
                // An `App` call reads its own arguments here: a window
                // handle, text, coordinates (`load_number` widens an int, as
                // the interpreter's `as_f64` does) and the button's id.
                if canonical == "app" {
                    self.app_call(code, data, name, args)?;
                    self.store(code, &Operand::Temp(*dest));
                    return Ok(());
                }
                // A `server` call reads its own arguments: its routines take
                // them in their own order, with a value's tag beside its word.
                for (position, arg) in args.iter().enumerate() {
                    if canonical == "server" {
                        break;
                    }
                    self.load(code, data, arg);
                    if position == 0 && name == "value" && self.kind(arg)? == Kind::Str {
                        code.call("rt_clusters_list");
                    }
                    // `ဒဿမ` and `စောင့်` take a double whatever their argument
                    // is: the interpreter converts through `as_f64`, so an int
                    // is widened here too.
                    if (name == "float" || name == "wait") && self.kind(arg)? == Kind::Int {
                        code.cvtsi2sd(XMM0, RAX);
                        code.movq_gpr_xmm(RAX, XMM0);
                    }
                    code.mov_rr(ARGS[position], RAX);
                }
                match name {
                    "int" => code.call("rt_random_int"),
                    "float" => code.call("rt_random_float"),
                    "value" => code.call("rt_random_value"),
                    // `ယခု` reads the operating system's clock.
                    "now" => code.call("rt_time_now"),
                    // `စောင့်` sleeps; the amount is already in `rdi`.
                    "wait" => code.call("rt_time_wait"),
                    // `json.stringify` / `json.pretty`: the value's tag and word
                    // go to the writer, indenting only for `pretty`.
                    "stringify" | "pretty" => {
                        let kind = self.kind(&args[0])?;
                        if kind == Kind::Dynamic {
                            // A dynamic value is the pair itself, so its tag
                            // and word come from the pair.
                            code.mov_rr(R10, RDI);
                            code.load_ptr_disp32(RDI, R10, 0);
                            code.load_ptr_disp32(RSI, R10, 8);
                        } else {
                            code.mov_rr(RSI, RDI);
                            code.mov_imm32(RDI, kind.tag() as i32);
                        }
                        code.mov_imm32(RDX, i32::from(name == "pretty"));
                        code.call("rt_json_write");
                    }
                    // `request.get(url)`: the same one request the `၏` form
                    // sends. A constant URL has its address built here; any
                    // other URL is read where the request is sent.
                    "get" if canonical == "request" => {
                        if let Operand::Const(Const::Str(url)) = &args[0] {
                            let endpoint = crate::backend::request_url::check(url, self.target)?;
                            if endpoint.secure() {
                                let message = endpoint.failure(*line);
                                let block = self.winhttp_block(
                                    data, &endpoint, "GET", &message, "E080",
                                );
                                code.xor_rr(RSI, RSI);
                                code.mov_data_address(RDI, block);
                                code.call("rt_winhttp_request");
                            } else {
                                let request = data.intern(&endpoint.request_text());
                                let message = data.intern(&endpoint.failure(*line));
                                let identity = data.intern("E080");
                                self.endpoint_address(code, data, &endpoint)?;
                                code.mov_rr(RSI, RAX);
                                code.mov_data_address(RDI, request);
                                code.mov_data_address(RDX, message);
                                code.mov_data_address(RCX, identity);
                                code.call("rt_http_get");
                            }
                        } else {
                            // The URL is checked at run time: a non-text one
                            // raises `E079` from its tag.
                            let kind = self.kind(&args[0])?;
                            self.load(code, data, &args[0]);
                            self.url_tag_word(code, kind);
                            code.mov_imm32_zero(RDX, *line as u32);
                            code.call("rt_http_url_get");
                        }
                    }
                    // `json.get(container, key, default)`: a dict is looked up
                    // and the default answers a missing key or any other
                    // container, exactly the interpreter's lenient read. A
                    // settled key that is not text can never match a text-keyed
                    // dict; a run-time key matches only when its tag is text.
                    "get" if canonical == "json" => {
                        let dest_kind = self.kind(&Operand::Temp(*dest))?;
                        let container_kind = self.kind(&args[0])?;
                        let key_kind = self.kind(&args[1])?;
                        let default_kind = self.kind(&args[2])?;
                        let key_may_match = matches!(key_kind, Kind::Str | Kind::Dynamic);
                        let is_dict =
                            container_kind == Kind::Dict || container_kind == Kind::Dynamic;
                        if is_dict && key_may_match {
                            let site = self.next_site();
                            let miss = format!("json_get_miss_{site}");
                            let found = format!("json_get_found_{site}");
                            let done = format!("json_get_done_{site}");
                            // A run-time key matches only when its tag is text;
                            // otherwise the answer is the default.
                            if key_kind == Kind::Dynamic {
                                code.mov_rr(R10, RSI);
                                code.load_ptr_disp32(R9, R10, 0);
                                code.cmp_imm32(R9, TAG_STR as i32);
                                code.jcc(CC_NE, &miss);
                                code.load_ptr_disp32(RSI, R10, 8);
                            }
                            // A run-time container is looked up when its tag is
                            // a dict; otherwise the answer is the default.
                            if container_kind == Kind::Dynamic {
                                code.mov_rr(R10, RDI);
                                code.load_ptr_disp32(RCX, R10, 0);
                                code.cmp_imm32(RCX, TAG_DICT as i32);
                                code.jcc(CC_NE, &miss);
                                code.load_ptr_disp32(RDI, R10, 8);
                            }
                            // Keep the default across the lookup.
                            code.push(RDX);
                            code.call("rt_json_get");
                            code.pop(RDX);
                            code.test_rr(RAX, RAX);
                            code.jcc(CC_NE, &found);
                            code.label(&miss);
                            // The default in the answer's own representation.
                            if dest_kind == Kind::Dynamic {
                                if default_kind == Kind::Dynamic {
                                    code.mov_rr(RAX, RDX);
                                } else {
                                    code.push(RDX);
                                    code.mov_imm32(RDI, 16);
                                    code.call("rt_alloc");
                                    code.pop(RDX);
                                    code.mov_imm32(RCX, default_kind.tag() as i32);
                                    code.store_ptr(RAX, RCX);
                                    code.store_ptr_disp32(RAX, 8, RDX);
                                }
                            } else if default_kind == Kind::Dynamic {
                                code.mov_rr(R10, RDX);
                                code.load_ptr_disp32(RAX, R10, 8);
                            } else {
                                code.mov_rr(RAX, RDX);
                            }
                            code.jmp(&done);
                            code.label(&found);
                            if dest_kind != Kind::Dynamic {
                                code.load_ptr_disp32(RAX, RAX, 8);
                            }
                            code.label(&done);
                        } else {
                            // The key can never match, or the container is not
                            // a dict: the answer is the default.
                            if dest_kind == Kind::Dynamic {
                                if default_kind == Kind::Dynamic {
                                    code.mov_rr(RAX, RDX);
                                } else {
                                    code.push(RDX);
                                    code.mov_imm32(RDI, 16);
                                    code.call("rt_alloc");
                                    code.pop(RDX);
                                    code.mov_imm32(RCX, default_kind.tag() as i32);
                                    code.store_ptr(RAX, RCX);
                                    code.store_ptr_disp32(RAX, 8, RDX);
                                }
                            } else if default_kind == Kind::Dynamic {
                                code.mov_rr(R10, RDX);
                                code.load_ptr_disp32(RAX, R10, 8);
                            } else {
                                code.mov_rr(RAX, RDX);
                            }
                        }
                    }
                    // `server.reply(status, body[, content_type])`: the status
                    // and the content type go straight through, and the body is
                    // a `{tag, word}` pair so the runtime can spell anything it
                    // holds. The answer is the response object a handler
                    // returns.
                    "reply" => {
                        let fname = data.intern(func);
                        self.load(code, data, &args[0]);
                        code.mov_rr(RDI, RAX);
                        self.load(code, data, &args[1]);
                        match self.kind(&args[1])? {
                            Kind::Dynamic => {
                                code.mov_rr(R11, RAX);
                                code.load_ptr_disp32(RDX, R11, 0);
                                code.load_ptr_disp32(RSI, R11, 8);
                            }
                            kind => {
                                code.mov_rr(RSI, RAX);
                                code.mov_imm32(RDX, kind.tag() as i32);
                            }
                        }
                        match args.get(2) {
                            Some(content_type) => {
                                self.load(code, data, content_type);
                                code.mov_rr(RCX, RAX);
                            }
                            None => {
                                let text = data.intern("text/plain; charset=utf-8");
                                code.mov_data_address(RCX, text);
                            }
                        }
                        code.mov_imm32(R8, *line as i32);
                        code.mov_data_address(R9, fname);
                        code.call("rt_server_reply");
                    }
                    // `server.redirect(url[, status])`: a 302 unless the
                    // program names another 3xx status.
                    "redirect" => {
                        let fname = data.intern(func);
                        match args.get(1) {
                            Some(status) => {
                                self.load(code, data, status);
                                code.mov_rr(RDI, RAX);
                            }
                            None => code.mov_imm32(RDI, 302),
                        }
                        self.load(code, data, &args[0]);
                        code.mov_rr(RSI, RAX);
                        code.mov_imm32(R8, *line as i32);
                        code.mov_data_address(R9, fname);
                        code.call("rt_server_redirect");
                    }
                    // `server.header(response, name, value)`: the runtime adds
                    // the header to a copy of the response, which is what the
                    // interpreter hands back.
                    "header" => {
                        let fname = data.intern(func);
                        self.load(code, data, &args[0]);
                        code.mov_rr(RDI, RAX);
                        self.load(code, data, &args[1]);
                        code.mov_rr(RSI, RAX);
                        self.load(code, data, &args[2]);
                        match self.kind(&args[2])? {
                            Kind::Dynamic => {
                                code.mov_rr(R11, RAX);
                                code.load_ptr_disp32(RDX, R11, 0);
                                code.load_ptr_disp32(RCX, R11, 8);
                            }
                            kind => {
                                code.mov_rr(RCX, RAX);
                                code.mov_imm32(RDX, kind.tag() as i32);
                            }
                        }
                        code.mov_imm32(R8, *line as i32);
                        code.mov_data_address(R9, fname);
                        code.call("rt_server_header");
                    }
                    // `json.parse` of a text written where the call is: the
                    // compiler's own parser reads it, so the tree is exactly
                    // the one an interpreting run would build.
                    // `file`: the disk work is a runtime routine per call.
                    // The path is always text (the analyzer refuses anything
                    // else), and a written value is spelled with the same
                    // display rules `print` uses.
                    "read" => {
                        code.mov_imm32(RSI, *line as i32);
                        code.call("rt_file_read");
                    }
                    "lines" => {
                        code.mov_imm32(RSI, *line as i32);
                        code.call("rt_file_lines");
                    }
                    "list" => {
                        code.mov_imm32(RSI, *line as i32);
                        code.call("rt_file_list");
                    }
                    "size" => {
                        code.mov_imm32(RSI, *line as i32);
                        code.call("rt_file_size");
                    }
                    "delete" => {
                        code.mov_imm32(RSI, *line as i32);
                        code.call("rt_file_delete");
                    }
                    "exists" => code.call("rt_file_exists"),
                    "write" | "append" => {
                        // The path must be text: a settled non-text or a
                        // dynamic value whose tag is not text raises the value
                        // model's `E144` with the line and the path's display
                        // text.
                        let done = format!("file_write_done_{}", self.next_site());
                        let ok = format!("file_path_ok_{}", self.next_site());
                        let normal = match self.kind(&args[0])? {
                            Kind::Str => true,
                            Kind::Dynamic => {
                                self.load(code, data, &args[0]);
                                code.mov_rr(R11, RAX);
                                code.load_ptr_disp32(R9, R11, 0);
                                code.load_ptr_disp32(R10, R11, 8);
                                code.cmp_imm32(R9, TAG_STR as i32);
                                code.jcc(CC_E, &ok);
                                self.raise_file_path(code, data, &args[0], func, *line)?;
                                code.jmp(&done);
                                code.label(&ok);
                                code.mov_rr(RDI, R10);
                                true
                            }
                            _ => {
                                self.raise_file_path(code, data, &args[0], func, *line)?;
                                code.jmp(&done);
                                false
                            }
                        };
                        if normal {
                            // The value is spelled with the value model's
                            // display rules: text as itself, numbers and
                            // booleans as their print form, collections and
                            // objects as their `repr`. The conversion routines
                            // use the argument registers, so the path is kept
                            // across the conversion (an even number of pushes
                            // keeps the stack 16-byte aligned).
                            code.push(RDI);
                            code.push(RDI);
                            self.to_str(code, data, &args[1])?;
                            code.mov_rr(RSI, RAX);
                            code.pop(RDI);
                            code.pop(RDI);
                            code.mov_imm32(RDX, *line as i32);
                            code.mov_imm32_zero(RCX, u32::from(name == "append"));
                            code.call("rt_file_store");
                        }
                        code.label(&done);
                    }
                    // `json.parse` of a known text is read here, by the same
                    // Rust parser the interpreter uses; any other text is read
                    // by `rt_json_parse`, the image's own reader.
                    "parse" => {
                        if let Operand::Const(Const::Str(text)) = &args[0] {
                            let tree = crate::stdlib::json::parse(text)
                                .map_err(super::json_parse_error)?;
                            json_constant(code, data, &tree);
                        } else {
                            // A non-text argument raises the value model's
                            // `E129` at run time with the call line and the
                            // function name; a dynamic value is checked by its
                            // tag first.
                            let message = format!(
                                "E129 လိုင်း {} တွင် ဆာဗာ၏ \"{}\" အလုပ်သည် JSON စာသား ကို စာသားအဖြစ် လိုအပ်ပါသည်။",
                                line, func
                            );
                            match self.kind(&args[0])? {
                                Kind::Str => {
                                    self.load(code, data, &args[0]);
                                    code.call("rt_json_parse");
                                }
                                Kind::Dynamic => {
                                    let ok = format!("json_parse_ok_{}", self.next_site());
                                    let done = format!("json_parse_done_{}", self.next_site());
                                    self.load(code, data, &args[0]);
                                    code.mov_rr(R11, RAX);
                                    code.load_ptr_disp32(R9, R11, 0);
                                    code.load_ptr_disp32(R10, R11, 8);
                                    code.cmp_imm32(R9, TAG_STR as i32);
                                    code.jcc(CC_E, &ok);
                                    self.raise_static(code, data, "E129", &message);
                                    code.mov_imm32_zero(RAX, 0);
                                    code.jmp(&done);
                                    code.label(&ok);
                                    code.mov_rr(RAX, R10);
                                    code.call("rt_json_parse");
                                    code.label(&done);
                                }
                                _ => {
                                    self.raise_static(code, data, "E129", &message);
                                    code.mov_imm32_zero(RAX, 0);
                                }
                            }
                        }
                    }
                    // `request.post(url, body)`: a constant URL has its head
                    // built here; any other URL is read where the request is
                    // sent. The body's length is only known when the program
                    // runs either way.
                    "post" => {
                        if let Operand::Const(Const::Str(url)) = &args[0] {
                            let endpoint =
                                crate::backend::request_url::check_post(url, self.target)?;
                            if endpoint.secure() {
                                let message = endpoint.post_failure(*line);
                                let block = self.winhttp_block(
                                    data, &endpoint, "POST", &message, "E081",
                                );
                                // The body's text is `str(body)`; WinHTTP sends
                                // it as the bytes of that descriptor.
                                self.to_str(code, data, &args[1])?;
                                code.mov_rr(RSI, RAX);
                                code.mov_data_address(RDI, block);
                                code.call("rt_winhttp_request");
                            } else {
                                let head = data.intern(&endpoint.post_head());
                                let tail = data.intern(endpoint.post_tail());
                                let message = data.intern(&endpoint.post_failure(*line));
                                let identity = data.intern("E081");
                                // The body's text is `str(body)`: a number's
                                // digits, `True`/`False`, `null`, or whatever a
                                // value read at run time displays as.
                                self.to_str(code, data, &args[1])?;
                                code.mov_data_address(RDI, head);
                                code.mov_rr(RDX, RAX);
                                code.mov_data_address(RSI, tail);
                                code.call("rt_http_post_request");
                                // The request text waits in the destination's slot
                                // while the address is built: a host name is looked
                                // up now, and that lookup clobbers the registers.
                                let slot = self.slots[dest];
                                code.store(slot, RAX);
                                self.endpoint_address(code, data, &endpoint)?;
                                code.mov_rr(RSI, RAX);
                                code.load(RDI, slot);
                                code.mov_data_address(RDX, message);
                                code.mov_data_address(RCX, identity);
                                code.call("rt_http_get");
                            }
                        } else {
                            // The URL is checked at run time: a non-text one
                            // raises `E079` from its tag.
                            let kind = self.kind(&args[0])?;
                            // The body's text waits in the destination's slot
                            // while the URL is read: a lookup and a slice copy
                            // clobber the registers.
                            self.to_str(code, data, &args[1])?;
                            let slot = self.slots[dest];
                            code.store(slot, RAX);
                            self.load(code, data, &args[0]);
                            self.url_tag_word(code, kind);
                            code.load(RDX, slot);
                            code.mov_imm32_zero(RCX, *line as u32);
                            code.call("rt_http_url_post");
                        }
                    }
                    // A route registration appends its entry to the run-time
                    // table (`rt_route_add`): a literal path is checked at
                    // build time too, a computed one is checked here where it
                    // runs. The call answers nothing, as it does when
                    // interpreted.
                    "route_get" | "route_post" | "route_put" | "route_delete" | "route_patch"
                    | "route" => {
                        let (method, path_arg, handler_arg) = if name == "route" {
                            let Operand::Const(Const::Str(method)) = &args[0] else {
                                return Err(unsupported(
                                    "a route whose method is computed at run time (the method, path and handler name have to be written where the route is registered)",
                                ));
                            };
                            (method.clone(), &args[1], &args[2])
                        } else {
                            let method = match name {
                                "route_get" => "GET",
                                "route_post" => "POST",
                                "route_put" => "PUT",
                                "route_delete" => "DELETE",
                                _ => "PATCH",
                            };
                            (method.to_string(), &args[0], &args[1])
                        };
                        let Operand::Const(Const::Str(handler)) = handler_arg else {
                            return Err(unsupported(
                                "a route whose handler is computed at run time (the handler name has to be written where the route is registered)",
                            ));
                        };
                        let kind = self.kind(path_arg)?;
                        let method_text = data.intern(&method);
                        let handler_text = data.intern(handler);
                        self.load(code, data, path_arg);
                        self.url_tag_word(code, kind);
                        code.push(RDI);
                        code.push(RSI);
                        code.mov_data_address(RDI, method_text);
                        code.mov_data_address(RSI, handler_text);
                        code.mov_imm32_zero(RDX, *line as u32);
                        code.pop(R8);
                        code.pop(RCX);
                        code.call("rt_route_add");
                    }
                    // `serve` takes over: the runtime owns the socket, the
                    // parser and the response, and two generated callbacks name
                    // the route and the handler that answers it. It returns
                    // only when the loop cannot start.
                    "serve" => {
                        if self.target == Target::MacX86_64 {
                            return Err(unsupported("serving on macOS"));
                        }
                        self.load(code, data, &args[0]);
                        code.mov_rr(RDI, RAX);
                        code.call("rt_serve");
                    }
                    other => return Err(unsupported(&format!("a library call to \"{other}\""))),
                }
                self.store(code, &Operand::Temp(*dest));
            }
            // A request through the `request` library. A constant URL has
            // its address, request line and failure text decided here, so the
            // runtime only sends bytes and reads the answer back. The URL is
            // checked again rather than trusted: the analyzer passes through
            // the same `check`, so a refusal cannot be reached twice in
            // different words. Any other URL is read where the request is
            // sent (`rt_http_url_get`).
            MirInst::HttpGet {
                dest, url, line, ..
            } => {
                if self.target == Target::MacX86_64 {
                    return Err(unsupported("an HTTP get on macOS"));
                }
                if let Operand::Const(Const::Str(text)) = url {
                    let endpoint = crate::backend::request_url::check(text, self.target)?;
                    if endpoint.secure() {
                        let message = endpoint.failure(*line);
                        let block =
                            self.winhttp_block(data, &endpoint, "GET", &message, "E080");
                        code.xor_rr(RSI, RSI);
                        code.mov_data_address(RDI, block);
                        code.call("rt_winhttp_request");
                    } else {
                        let request = data.intern(&endpoint.request_text());
                        let message = data.intern(&endpoint.failure(*line));
                        let identity = data.intern("E080");
                        self.endpoint_address(code, data, &endpoint)?;
                        code.mov_rr(RSI, RAX);
                        code.mov_data_address(RDI, request);
                        code.mov_data_address(RDX, message);
                        code.mov_data_address(RCX, identity);
                        code.call("rt_http_get");
                    }
                } else {
                    // The URL is checked at run time: a non-text one raises
                    // `E079` from its tag.
                    let kind = self.kind(url)?;
                    self.load(code, data, url);
                    self.url_tag_word(code, kind);
                    code.mov_imm32_zero(RDX, *line as u32);
                    code.call("rt_http_url_get");
                }
                self.store(code, &Operand::Temp(*dest));
            }
            MirInst::Len { dest, value } => {
                // A collection descriptor keeps its length in the second word;
                // a text's length is its cluster count, which the runtime
                // builds into the same shape. A dynamic value is the element's
                // own `{ tag, word }` pair, so the runtime dispatches on the
                // tag it was stored with.
                let kind = self.kind(value)?;
                self.load(code, data, value);
                if kind == Kind::Dynamic {
                    code.mov_rr(RDI, RAX);
                    code.call("rt_dyn_len");
                } else {
                    if kind == Kind::Str {
                        code.call("rt_clusters_list");
                    }
                    code.load_ptr_disp32(RAX, RAX, 8);
                }
                self.store(code, &Operand::Temp(*dest));
            }
            MirInst::Destructure { names, value, line } => {
                let value_kind = self.kind(value)?;
                let site = self.next_site();
                if value_kind == Kind::Dynamic {
                    // The value carries its tag at run time: only a list or a
                    // tuple can be split (`E154` otherwise), and its length is
                    // read from the descriptor (`E155` when it disagrees).
                    self.load(code, data, value);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(RDI, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    let ok = format!("destructure_dyn_ok{site}");
                    let done = format!("destructure_dyn_done{site}");
                    code.cmp_imm32(RDI, TAG_LIST as i32);
                    code.jcc(CC_E, &ok);
                    code.cmp_imm32(RDI, TAG_TUPLE as i32);
                    code.jcc(CC_E, &ok);
                    code.call("rt_dyn_kind_name");
                    code.mov_rr(RCX, RAX);
                    let prefix = data.intern(&format!(
                        "E154 လိုင်း {} တွင် ခွဲထုတ်ရန် စာရင်း သို့မဟုတ် tuple လိုအပ်ပါသည်၊ ",
                        line
                    ));
                    code.mov_data_address(RAX, prefix);
                    code.call("rt_concat_str");
                    code.mov_rr(R8, RAX);
                    let suffix = data.intern(" ရပါသည်။");
                    code.mov_data_address(RCX, suffix);
                    code.mov_rr(RAX, R8);
                    code.call("rt_concat_str");
                    code.mov_rr(R8, RAX);
                    let identity = data.intern("E154");
                    code.mov_rr(RAX, R8);
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.mov_imm32_zero(RAX, 0);
                    code.call("rt_report_error");
                    code.jmp(&done);
                    code.label(&ok);
                    code.load_ptr_disp32(RCX, R11, 8);
                    code.cmp_imm32(RCX, names.len() as i32);
                    let count_ok = format!("destructure_dyn_count_ok{site}");
                    code.jcc(CC_E, &count_ok);
                    code.mov_imm32(RDI, *line as i32);
                    code.mov_imm32(RSI, names.len() as i32);
                    code.mov_rr(RDX, RCX);
                    code.call("rt_panic_destructure_count");
                    code.label(&count_ok);
                    for (position, var) in names.iter().enumerate() {
                        let slot = self.var_slots[var];
                        if self.var_kinds.get(var) == Some(&Kind::Dynamic) {
                            code.mov_rr(RAX, R11);
                            code.add_imm32(RAX, 16 + 16 * position as i32);
                            code.store(slot, RAX);
                        } else {
                            code.load_ptr_disp32(RAX, R11, 24 + position as i32 * 16);
                            code.store(slot, RAX);
                        }
                    }
                    code.label(&done);
                } else {
                    // The descriptor keeps its length in the second word, so a
                    // count that disagrees with the names is the interpreter's
                    // `E155`, with the statement's line and both numbers. Every
                    // item is then one `{ tag, word }` pair at a fixed offset;
                    // the word alone is what a binding holds, unless the binding
                    // itself carries a tag (a mixed element).
                    self.load(code, data, value);
                    code.mov_rr(R11, RAX);
                    code.load_ptr_disp32(RCX, R11, 8);
                    code.cmp_imm32(RCX, names.len() as i32);
                    let ok = format!("destructure_ok{site}");
                    code.jcc(CC_E, &ok);
                    code.mov_imm32(RDI, *line as i32);
                    code.mov_imm32(RSI, names.len() as i32);
                    code.mov_rr(RDX, RCX);
                    code.call("rt_panic_destructure_count");
                    code.label(&ok);
                    for (position, var) in names.iter().enumerate() {
                        let slot = self.var_slots[var];
                        if self.var_kinds.get(var) == Some(&Kind::Dynamic) {
                            code.mov_rr(RAX, R11);
                            code.add_imm32(RAX, 16 + 16 * position as i32);
                            code.store(slot, RAX);
                        } else {
                            code.load_ptr_disp32(RAX, R11, 24 + position as i32 * 16);
                            code.store(slot, RAX);
                        }
                    }
                }
            }
            MirInst::StoreIndex {
                base,
                indices,
                value,
                line,
            } => {
                let base_kind = self.kind(base)?;
                // The write replaces the base's descriptor with a copy carrying
                // the change, which is the interpreter's value semantics: a
                // second binding of the same collection keeps its own contents.
                // The base is a variable, or the temporary that holds the inner
                // collection of a nested write.
                let index = indices
                    .first()
                    .ok_or_else(|| unsupported("an index with no part"))?;
                let value_kind = self.kind(value)?;
                // A settled value that cannot be written through an index (an
                // object, a number, a bool, null) raises the value model's E051
                // at run time, with the statement's line.
                if !matches!(
                    base_kind,
                    Kind::List
                        | Kind::Tuple
                        | Kind::Set
                        | Kind::Dict
                        | Kind::Str
                        | Kind::Dynamic
                ) {
                    let message = format!(
                        "E051 လိုင်း {} တွင် {} ကို အညွှန်း ယူ၍မရပါ။",
                        line,
                        base_kind.mm_name()
                    );
                    self.raise_static(code, data, "E051", &message);
                    return Ok(());
                }
                let index_kind = self.kind(index)?;
                let allow_str = base_kind == Kind::Dict || base_kind == Kind::Dynamic;
                if base_kind != Kind::Dict
                    && self.index_kind_refused(code, data, index, *line, allow_str)?
                {
                    return Ok(());
                }
                if base_kind == Kind::Dynamic {
                    // The base carries its tag at run time: dispatch to the
                    // sequence, set or dict write and put the new descriptor
                    // back into the same pair.
                    let site = self.next_site();
                    let index_skip = format!("store_dyn_index_skip_{site}");
                    self.load(code, data, base);
                    code.mov_rr(R11, RAX);
                    if index_kind == Kind::Str {
                        self.load(code, data, index);
                        code.mov_rr(RCX, RAX);
                        code.mov_imm32(RSI, TAG_STR as i32);
                    } else if index_kind == Kind::Dynamic {
                        // The key carries its own tag: int and float become a
                        // sequence position, text is a dict key, and any other
                        // tag reaches the runtime so it raises the right error.
                        self.load(code, data, index);
                        code.mov_rr(R10, RAX);
                        code.load_ptr_disp32(RSI, R10, 0);
                        code.load_ptr_disp32(RCX, R10, 8);
                    } else {
                        self.load_int_index(code, data, index, *line, Some(&index_skip))?;
                        code.mov_rr(RCX, RAX);
                        code.mov_imm32(RSI, TAG_INT as i32);
                    }
                    if value_kind == Kind::Dynamic {
                        self.load_tagged(code, data, value)?;
                    } else {
                        self.load(code, data, value);
                        code.mov_rr(RDX, RAX);
                        code.mov_imm32(RDI, value_kind.tag() as i32);
                    }
                    code.mov_imm32(R8, *line as i32);
                    code.load_ptr_disp32(R10, R11, 0);
                    code.load_ptr_disp32(RAX, R11, 8);
                    let seq = format!("store_dyn_seq_{site}");
                    let dict = format!("store_dyn_dict_{site}");
                    let set = format!("store_dyn_set_{site}");
                    let bad = format!("store_dyn_bad_{site}");
                    let finish = format!("store_dyn_finish_{site}");
                    let done = format!("store_dyn_done_{site}");
                    code.cmp_imm32(R10, TAG_LIST as i32);
                    code.jcc(CC_E, &seq);
                    code.cmp_imm32(R10, TAG_TUPLE as i32);
                    code.jcc(CC_E, &seq);
                    code.cmp_imm32(R10, TAG_DICT as i32);
                    code.jcc(CC_E, &dict);
                    code.cmp_imm32(R10, TAG_SET as i32);
                    code.jcc(CC_E, &set);
                    code.jmp(&bad);
                    code.label(&seq);
                    let seq_int = format!("store_dyn_seq_int_{site}");
                    let seq_bad = format!("store_dyn_seq_bad_{site}");
                    code.cmp_imm32(RSI, TAG_INT as i32);
                    code.jcc(CC_E, &seq_int);
                    code.cmp_imm32(RSI, TAG_FLOAT as i32);
                    code.jcc(CC_NE, &seq_bad);
                    code.mov_rr(RAX, RCX);
                    self.float_index_to_int(code, data, *line, Some(&done));
                    code.mov_rr(RCX, RAX);
                    code.jmp(&seq_int);
                    code.label(&seq_bad);
                    self.index_error(code, data, *line);
                    code.jmp(&done);
                    code.label(&seq_int);
                    code.call("rt_store_seq");
                    code.jmp(&finish);
                    code.label(&dict);
                    code.call("rt_store_dict_key");
                    code.jmp(&finish);
                    code.label(&set);
                    let set_int = format!("store_dyn_set_int_{site}");
                    let set_bad = format!("store_dyn_set_bad_{site}");
                    code.cmp_imm32(RSI, TAG_INT as i32);
                    code.jcc(CC_E, &set_int);
                    code.cmp_imm32(RSI, TAG_FLOAT as i32);
                    code.jcc(CC_NE, &set_bad);
                    code.mov_rr(RAX, RCX);
                    self.float_index_to_int(code, data, *line, Some(&done));
                    code.mov_rr(RCX, RAX);
                    code.jmp(&set_int);
                    code.label(&set_bad);
                    self.index_error(code, data, *line);
                    code.jmp(&done);
                    code.label(&set_int);
                    code.call("rt_store_set");
                    code.jmp(&finish);
                    code.label(&bad);
                    let not_str = format!("store_dyn_not_str_{site}");
                    code.cmp_imm32(R10, TAG_STR as i32);
                    code.jcc(CC_NE, &not_str);
                    let message = data.intern(&format!(
                        "E139 လိုင်း {line} တွင် စာသား၏ အက္ခရာကို ပြောင်း၍မရပါ။ စာသားအသစ်တစ်ခု ဖန်တီးပါ။"
                    ));
                    let identity = data.intern("E139");
                    code.mov_data_address(RAX, message);
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.jmp(&done);
                    code.label(&not_str);
                    code.mov_rr(RDI, R10);
                    code.call("rt_dyn_kind_name");
                    code.mov_rr(R8, RAX);
                    let prefix = data.intern(&format!("E051 လိုင်း {} တွင် ", line));
                    let suffix = data.intern(" ကို အညွှန်း ယူ၍မရပါ။");
                    code.mov_data_address(RAX, prefix);
                    code.mov_rr(RCX, R8);
                    code.call("rt_concat_str");
                    code.mov_rr(R8, RAX);
                    code.mov_data_address(RCX, suffix);
                    code.mov_rr(RAX, R8);
                    code.call("rt_concat_str");
                    code.mov_rr(R8, RAX);
                    let identity = data.intern("E051");
                    code.mov_rr(RAX, R8);
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.jmp(&done);
                    code.label(&finish);
                    code.mov_rr(R10, RAX);
                    self.load(code, data, base);
                    code.store_ptr_disp32(RAX, 8, R10);
                    code.label(&done);
                    code.label(&index_skip);
                    return Ok(());
                }
                // `rax` base, `rcx` index/key, `rdx` value word, `rdi` value
                // tag, `r8` source line (for the E049 text).
                let store_skip = format!("store_index_skip_{}", self.next_site());
                self.load(code, data, base);
                code.mov_rr(R11, RAX);
                if base_kind == Kind::Dict {
                    self.load(code, data, index);
                    if index_kind == Kind::Dynamic {
                        code.mov_rr(R10, RAX);
                        code.load_ptr_disp32(RSI, R10, 0);
                        code.load_ptr_disp32(RCX, R10, 8);
                    } else {
                        code.mov_rr(RCX, RAX);
                        code.mov_imm32(RSI, index_kind.tag() as i32);
                    }
                } else if index_kind == Kind::Str {
                    self.load(code, data, index);
                    code.mov_rr(RCX, RAX);
                } else {
                    self.load_int_index(code, data, index, *line, Some(&store_skip))?;
                    code.mov_rr(RCX, RAX);
                }
                if value_kind == Kind::Dynamic {
                    self.load_tagged(code, data, value)?;
                } else {
                    self.load(code, data, value);
                    code.mov_rr(RDX, RAX);
                    code.mov_imm32(RDI, value_kind.tag() as i32);
                }
                code.mov_imm32(R8, *line as i32);
                code.mov_rr(RAX, R11);
                // Text is immutable (`src/value/mod.rs` `set_index`): the
                // statement compiles and raises the interpreter's `E139` with
                // its own line. The sentence is built here, because the line is
                // known at build time, and the identity is the code a clause
                // matches. The binding is left as it was, so a caught write
                // keeps the old text.
                if base_kind == Kind::Str {
                    let message = data.intern(&format!(
                        "E139 လိုင်း {line} တွင် စာသား၏ အက္ခရာကို ပြောင်း၍မရပါ။ စာသားအသစ်တစ်ခု ဖန်တီးပါ။"
                    ));
                    let identity = data.intern("E139");
                    code.mov_data_address(RAX, message);
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    return Ok(());
                }
                match base_kind {
                    Kind::List | Kind::Tuple => code.call("rt_store_seq"),
                    Kind::Set => code.call("rt_store_set"),
                    Kind::Dict => code.call("rt_store_dict_key"),
                    other => return Err(unsupported(&format!("a store into a {}", other.name()))),
                }
                // The copy is now what the base holds.
                self.store(code, base);
                code.label(&store_skip);
            }
            MirInst::Items { dest, value, line } => {
                // What a `for` loop walks has to be a sequence `Len`/`Index`
                // can read. A list, tuple or set already is one; a dict's keys
                // are copied into a fresh list by the runtime, which is the
                // order the interpreter's dict iteration yields.
                let kind = self.kind(value)?;
                self.load(code, data, value);
                match kind {
                    // A settled non-iterable value (object, bool, null,
                    // function) cannot be iterated: the value model raises E045
                    // at run time, with the loop's line.
                    Kind::Object | Kind::Bool | Kind::Null | Kind::Fn => {
                        let kind_name = if kind == Kind::Fn {
                            "function"
                        } else {
                            kind.mm_name()
                        };
                        let message = format!(
                            "E045 လိုင်း {} တွင် {} ကို for ကွင်းဖြင့် ထပ်ခါထပ်ခါ လည်ပတ်၍မရပါ။",
                            line, kind_name
                        );
                        self.raise_static(code, data, "E045", &message);
                        code.mov_imm32_zero(RAX, 0);
                        self.store(code, &Operand::Temp(*dest));
                        return Ok(());
                    }
                    Kind::Dict => code.call("rt_items_dict"),
                    // A text iterates its clusters, in order.
                    Kind::Str => code.call("rt_clusters_list"),
                    Kind::List | Kind::Tuple | Kind::Set => {}
                    // A numeric source is the interpreter's auto-range: the
                    // loop walks the ints below it. A float bound is rounded
                    // up, so `for i in 2.5` runs for 0, 1 and 2.
                    Kind::Int => code.call("rt_items_range_int"),
                    Kind::Float => {
                        self.round_call(code, data, value, Builtin::Ceil)?;
                        code.call("rt_items_range_int");
                    }
                    // A value whose tag is only known at run time: dispatch on
                    // that tag. A list, tuple or set is already the sequence
                    // the loop walks; a dict, a text and a number go through
                    // the same helpers as the static cases.
                    Kind::Dynamic => {
                        let site = self.next_site();
                        let seq = format!("items_dyn_seq_{site}");
                        let dict = format!("items_dyn_dict_{site}");
                        let text = format!("items_dyn_text_{site}");
                        let int = format!("items_dyn_int_{site}");
                        let float = format!("items_dyn_float_{site}");
                        let bad = format!("items_dyn_bad_{site}");
                        let done = format!("items_dyn_done_{site}");
                        code.mov_rr(R10, RAX);
                        code.load_ptr_disp32(RDI, R10, 0);
                        code.load_ptr_disp32(R11, R10, 8);
                        for (tag, label) in [
                            (TAG_LIST, &seq),
                            (TAG_TUPLE, &seq),
                            (TAG_SET, &seq),
                        ] {
                            code.cmp_imm32(RDI, tag as i32);
                            code.jcc(CC_E, label);
                        }
                        code.cmp_imm32(RDI, TAG_DICT as i32);
                        code.jcc(CC_E, &dict);
                        code.cmp_imm32(RDI, TAG_STR as i32);
                        code.jcc(CC_E, &text);
                        code.cmp_imm32(RDI, TAG_INT as i32);
                        code.jcc(CC_E, &int);
                        code.cmp_imm32(RDI, TAG_FLOAT as i32);
                        code.jcc(CC_E, &float);
                        code.jmp(&bad);
                        code.label(&seq);
                        code.mov_rr(RAX, R11);
                        code.jmp(&done);
                        code.label(&dict);
                        code.mov_rr(RAX, R11);
                        code.call("rt_items_dict");
                        code.jmp(&done);
                        code.label(&text);
                        code.mov_rr(RAX, R11);
                        code.call("rt_clusters_list");
                        code.jmp(&done);
                        code.label(&int);
                        code.mov_rr(RAX, R11);
                        code.call("rt_items_range_int");
                        code.jmp(&done);
                        code.label(&float);
                        code.movq_xmm_gpr(XMM0, R11);
                        self.round_xmm0(code, Builtin::Ceil);
                        code.call("rt_items_range_int");
                        code.jmp(&done);
                        code.label(&bad);
                        code.call("rt_dyn_kind_name");
                        code.mov_rr(RCX, RAX);
                        let prefix = data.intern(&format!("E045 လိုင်း {} တွင် ", line));
                        code.mov_data_address(RAX, prefix);
                        code.call("rt_concat_str");
                        code.mov_rr(R8, RAX);
                        let suffix = data.intern(" ကို for ကွင်းဖြင့် ထပ်ခါထပ်လည်ပတ်၍မရပါ။");
                        code.mov_data_address(RCX, suffix);
                        code.mov_rr(RAX, R8);
                        code.call("rt_concat_str");
                        code.mov_rr(R8, RAX);
                        let identity = data.intern("E045");
                        code.mov_rr(RAX, R8);
                        code.mov_data_address(RCX, identity);
                        code.call("rt_raise_panic");
                        code.mov_imm32_zero(RAX, 0);
                        code.call("rt_report_error");
                        code.label(&done);
                    }
                }
                self.store(code, &Operand::Temp(*dest));
            }
            other => return Err(unsupported(&format!("{:?}", other))),
        }
        Ok(())
    }

    /// What a call through this value has to get right.
    fn fn_shape(&self, operand: &Operand) -> Result<super::FnShape, String> {
        match operand {
            Operand::Temp(temp) => self.fn_shapes.get(temp).copied(),
            Operand::Var(var) => self.var_fn_shapes.get(var).copied(),
            _ => None,
        }
        .ok_or_else(|| unsupported("a call through a value whose signature is not known"))
    }

    /// The argument marshalling of `call`, ending in `call r10`.
    /// Call the routine whose descriptor is in `rax` (a capturing value): the
    /// descriptor goes to `r11` for the prologue, and the code word to `r10`.
    fn indirect_call_with_captures(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        args: &[Operand],
    ) {
        let extra = args.len().saturating_sub(MAX_ARGS);
        let stack_area = (((extra * 8 + 15) / 16) * 16) as u32;
        let regs = args.len().min(MAX_ARGS);
        let reg_area = (((regs * 8 + 15) / 16) * 16) as u32;
        let desc_off = stack_area + reg_area;
        let area = desc_off + 16;
        code.sub_rsp(area);
        code.store_rsp32(desc_off as i32, RAX);
        for (position, arg) in args.iter().enumerate() {
            self.load(code, data, arg);
            let offset = if position < MAX_ARGS {
                stack_area + (position * 8) as u32
            } else {
                ((position - MAX_ARGS) * 8) as u32
            };
            code.store_rsp32(offset as i32, RAX);
        }
        for position in 0..regs {
            code.load_rsp32(
                ARGS[position],
                (stack_area + (position * 8) as u32) as i32,
            );
        }
        code.load_rsp32(R11, desc_off as i32);
        code.load_ptr(R10, R11);
        code.call_reg(R10);
        code.add_rsp(area);
    }

    fn indirect_call(&mut self, code: &mut Code, data: &mut Data, args: &[Operand]) {
        let extra = args.len().saturating_sub(MAX_ARGS);
        let stack_area = (((extra * 8 + 15) / 16) * 16) as u32;
        let regs = args.len().min(MAX_ARGS);
        let reg_area = (((regs * 8 + 15) / 16) * 16) as u32;
        let area = stack_area + reg_area;
        if area > 0 {
            code.sub_rsp(area);
        }
        for (position, arg) in args.iter().enumerate() {
            self.load(code, data, arg);
            let offset = if position < MAX_ARGS {
                stack_area + (position * 8) as u32
            } else {
                ((position - MAX_ARGS) * 8) as u32
            };
            code.store_rsp32(offset as i32, RAX);
        }
        for position in 0..regs {
            code.load_rsp32(
                ARGS[position],
                (stack_area + (position * 8) as u32) as i32,
            );
        }
        code.call_reg(R10);
        if area > 0 {
            code.add_rsp(area);
        }
    }

    /// Emit a list or tuple descriptor: `{ kind, len, [tag, word] * len }`.
    /// The tag for each element is the static kind the analyzer settled, so a
    /// homogeneous literal needs no per-element dispatch at construction.
    fn sequence(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        dest: Temp,
        kind: Kind,
        items: &[Operand],
    ) -> Result<(), String> {
        for item in items {
            if self.kind(item)? == Kind::Fn {
                return Err(unsupported("a collection holding a function value"));
            }
        }
        let size = 16 + 16 * items.len() as i32;
        code.mov_imm32(RDI, size);
        code.call("rt_alloc");
        code.mov_rr(R11, RAX);
        code.mov_imm32(RCX, kind.tag() as i32);
        code.store_ptr_disp32(R11, 0, RCX);
        code.mov_imm32(RCX, items.len() as i32);
        code.store_ptr_disp32(R11, 8, RCX);
        for (position, item) in items.iter().enumerate() {
            let offset = 16 + 16 * position as i32;
            self.load_tagged(code, data, item)?;
            code.store_ptr_disp32(R11, offset, RDI);
            code.store_ptr_disp32(R11, offset + 8, RDX);
        }
        code.mov_rr(RAX, R11);
        self.store(code, &Operand::Temp(dest));
        Ok(())
    }

    /// Emit a fresh descriptor of `kind` with room for `elements` members
    /// (a dict pair counts as one) and length 0. One allocation covers the
    /// whole literal, so the runtime can fill it in place.
    fn sized_collection(&self, code: &mut Code, kind: Kind, elements: i32, dest: Temp) {
        let stride = if kind == Kind::Dict { 32 } else { 16 };
        code.mov_imm32(RDI, 16 + stride * elements);
        code.call("rt_alloc");
        code.mov_imm32(RCX, kind.tag() as i32);
        code.store_ptr_disp32(RAX, 0, RCX);
        code.mov_imm32_zero(RCX, 0);
        code.store_ptr_disp32(RAX, 8, RCX);
        self.store(code, &Operand::Temp(dest));
    }

    /// Build a set in one descriptor: the runtime's `rt_fill_set` appends the
    /// member that is not already present, which is the interpreter's
    /// insertion-ordered deduplication -- a member that already lives in the
    /// set keeps the position it first had. This is the path for a literal
    /// with a run-time member, where `dedup_set` cannot see the value before
    /// the program runs. A loop that rebuilds the literal therefore allocates
    /// once per evaluation instead of once per member.
    fn runtime_set(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        dest: Temp,
        items: &[Operand],
    ) -> Result<(), String> {
        self.sized_collection(code, Kind::Set, items.len() as i32, dest);
        for item in items {
            // `rax` base, `rdx` the member word and `rdi` its tag. Dedup can
            // only drop a member, so the literal's capacity is never exceeded.
            self.load_tagged(code, data, item)?;
            self.load(code, data, &Operand::Temp(dest));
            code.call("rt_fill_set");
            self.store(code, &Operand::Temp(dest));
        }
        Ok(())
    }

    /// Build a dict in one descriptor: `rt_fill_dict` appends a key it has not
    /// seen and updates the value of one it has, so a key keeps the position
    /// it first had and takes the last value. This is the path for a literal
    /// with a run-time key, where `dedup_dict` cannot compare the key before
    /// the program runs. Like a set, a dict literal rebuilt in a loop costs one
    /// allocation per evaluation.
    fn runtime_dict(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        dest: Temp,
        pairs: &[(Operand, Operand)],
    ) -> Result<(), String> {
        self.sized_collection(code, Kind::Dict, pairs.len() as i32, dest);
        for (key, value) in pairs {
            // `rax` base, `rcx` the key, `rdx` the value word and `rdi` its
            // tag. A repeated key overwrites in place, so the capacity is
            // never exceeded.
            self.load(code, data, key);
            code.mov_rr(RCX, RAX);
            self.load_tagged(code, data, value)?;
            self.load(code, data, &Operand::Temp(dest));
            code.call("rt_fill_dict");
            self.store(code, &Operand::Temp(dest));
        }
        Ok(())
    }

    /// Emit a dict descriptor: `{ TAG_DICT, len, [key_tag, key, val_tag, val] }
    /// * len`. Keys are string literals, deduplicated by the analyzer/codegen;
    /// a run-time key needs the runtime's hash/equality and is refused.
    fn dictionary(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        dest: Temp,
        pairs: &[(Operand, Operand)],
    ) -> Result<(), String> {
        let size = 16 + 32 * pairs.len() as i32;
        code.mov_imm32(RDI, size);
        code.call("rt_alloc");
        code.mov_rr(R11, RAX);
        code.mov_imm32(RCX, Kind::Dict.tag() as i32);
        code.store_ptr_disp32(R11, 0, RCX);
        code.mov_imm32(RCX, pairs.len() as i32);
        code.store_ptr_disp32(R11, 8, RCX);
        for (position, (key, value)) in pairs.iter().enumerate() {
            let offset = 16 + 32 * position as i32;
            self.load(code, data, key);
            code.store_ptr_disp32(R11, offset + 8, RAX);
            code.mov_imm32(RCX, Kind::Str.tag() as i32);
            code.store_ptr_disp32(R11, offset, RCX);
            self.load_tagged(code, data, value)?;
            code.store_ptr_disp32(R11, offset + 16, RDI);
            code.store_ptr_disp32(R11, offset + 24, RDX);
        }
        code.mov_rr(RAX, R11);
        self.store(code, &Operand::Temp(dest));
        Ok(())
    }

    /// Call `callee(index)`: evaluate the arguments left to right into a
    /// scratch area, load them into the argument registers, and call.
    fn call(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        index: usize,
        args: &[Operand],
    ) -> Result<(), String> {
        // The scratch area is a multiple of 16 so a call made while an earlier
        // argument is being evaluated still sees an aligned stack. A capturing
        // routine also needs one more slot: the descriptor is made first and
        // kept there while the arguments are evaluated, because that may call
        // `rt_alloc` and clobber `r11`.
        let capturing = self
            .fn_captures
            .get(index)
            .map_or(false, |list| !list.is_empty());
        // Extra arguments go on the stack at [rsp] in order; the first six go
        // through the argument registers. Both areas are sized to keep rsp
        // 16-byte aligned before the call. The stack area stays in place until
        // the callee returns.
        let extra = args.len().saturating_sub(MAX_ARGS);
        let stack_area = (((extra * 8 + 15) / 16) * 16) as u32;
        let regs = args.len().min(MAX_ARGS);
        let reg_area = (((regs * 8 + 15) / 16) * 16) as u32;
        let capture_off = stack_area + reg_area;
        let area = capture_off + if capturing { 16 } else { 0 };
        if area > 0 {
            code.sub_rsp(area);
        }
        if capturing {
            self.load_fn(code, data, index);
            code.store_rsp32(capture_off as i32, RAX);
        }
        for (position, arg) in args.iter().enumerate() {
            let kind = self.kind(arg)?;
            self.load(code, data, arg);
            if kind != Kind::Dynamic
                && self
                    .param_kinds
                    .get(index)
                    .and_then(|params| params.get(position))
                    .copied()
                    == Some(Kind::Dynamic)
            {
                code.mov_imm32(RDI, kind.tag() as i32);
                code.call("rt_pair_make");
            }
            let offset = if position < MAX_ARGS {
                stack_area + (position * 8) as u32
            } else {
                ((position - MAX_ARGS) * 8) as u32
            };
            code.store_rsp32(offset as i32, RAX);
        }
        for position in 0..regs {
            code.load_rsp32(
                ARGS[position],
                (stack_area + (position * 8) as u32) as i32,
            );
        }
        if capturing {
            code.load_rsp32(R11, capture_off as i32);
        }
        code.call(&function_label(index));
        if area > 0 {
            code.add_rsp(area);
        }
        Ok(())
    }

    /// Emit `str(value)`, leaving a string descriptor in `rax`: a string is
    /// itself, an int its decimal text, a float its print form and a bool
    /// `True`/`False` (the interpreter's display). The fresh descriptors come
    /// from the heap.
    fn to_str(&self, code: &mut Code, data: &mut Data, value: &Operand) -> Result<(), String> {
        let kind = self.kind(value)?;
        self.load(code, data, value);
        match kind {
            Kind::Str => {}
            Kind::Int => code.call("rt_str_int"),
            Kind::Float => code.call("rt_str_float"),
            Kind::Bool => code.call("rt_str_bool"),
            Kind::Null => {
                let text = data.intern("null");
                code.mov_data_address(RAX, text);
            }
            // A value whose kind is only known at run time carries its tag
            // beside its word: the runtime spells whatever that tag names,
            // exactly as `display` does (`rt_join_repr`'s mode 0).
            Kind::Dynamic => {
                code.mov_rr(R11, RAX);
                code.load_ptr_disp32(RDI, R11, 0);
                code.load_ptr_disp32(RAX, R11, 8);
                code.call("rt_str_dynamic");
            }
            // A function value's text is the label `analyze` settled.
            Kind::Fn => {
                let label = self
                    .fn_label(value)
                    .ok_or_else(|| unsupported("a `str` of a function value"))?;
                let text = data.intern(&label);
                code.mov_data_address(RAX, text);
            }
            // `str(object)` and `{object}` interpolation are the object's
            // `repr`, the same text `print` writes.
            Kind::Object => {
                code.mov_rr(RDI, RAX);
                code.call("rt_obj_to_str");
            }
            // A collection's display text is its `repr` brackets, written by
            // the same helper a dynamic `str` uses (mode 0).
            Kind::List | Kind::Tuple | Kind::Set | Kind::Dict => {
                code.mov_rr(R10, RAX);
                let tag = kind_tag(kind).unwrap_or(TAG_LIST) as i32;
                code.mov_imm32(RDI, tag);
                code.mov_rr(RAX, R10);
                code.call("rt_str_dynamic");
            }
            other => return Err(unsupported(&format!("a `str` of a {}", other.name()))),
        }
        Ok(())
    }

    /// The text `print`/`str` writes for a function value. A value whose
    /// routine is in the operand itself names it by index; one read through a
    /// temporary or a binding uses the label `analyze` recorded.
    fn fn_label(&self, value: &Operand) -> Option<String> {
        match value {
            Operand::Fn(index) => match self.names.get(*index) {
                Some(name) if name != "<lambda>" => Some(name.clone()),
                _ => Some("<fn>".to_string()),
            },
            Operand::Temp(temp) => self.fn_labels.get(temp).cloned(),
            Operand::Var(var) => self.var_fn_labels.get(var).cloned(),
            _ => None,
        }
    }

    /// Convert the double in `xmm0` to its saturating `as i64`: NaN is 0,
    /// anything at or past 2^63 is `i64::MAX`, and anything below -2^63 is
    /// `i64::MIN`. That is the interpreter's cast, and `sum` uses it for its
    /// integer answer.
    fn float_to_int(&mut self, code: &mut Code) {
        let site = self.next_site();
        let nan = format!("f2i_nan_{site}");
        let big = format!("f2i_big_{site}");
        let small = format!("f2i_small_{site}");
        let done = format!("f2i_done_{site}");
        code.ucomisd(XMM0, XMM0);
        code.jcc(CC_P, &nan);
        code.mov_imm64(RCX, 0x43E0_0000_0000_0000);
        code.movq_xmm_gpr(XMM1, RCX);
        code.ucomisd(XMM0, XMM1);
        code.jcc(CC_AE, &big);
        // `-2^63` itself converts, so only a strictly smaller value saturates.
        code.mov_imm64(RCX, 0xC3E0_0000_0000_0000);
        code.movq_xmm_gpr(XMM1, RCX);
        code.ucomisd(XMM0, XMM1);
        code.jcc(CC_B, &small);
        code.cvttsd2si(RAX, XMM0);
        code.jmp(&done);
        code.label(&nan);
        code.mov_imm32_zero(RAX, 0);
        code.jmp(&done);
        code.label(&big);
        code.mov_imm64(RAX, i64::MAX as u64);
        code.jmp(&done);
        code.label(&small);
        code.mov_imm64(RAX, i64::MIN as u64);
        code.label(&done);
    }

    /// Emit `abs`, `min` or `max`, leaving the result in `rax`.
    ///
    /// `abs` of an int is the value or its negation; of a float it is the
    /// bits with the sign bit cleared, so `-0.0` becomes `0.0` and a NaN stays
    /// a NaN. `min`/`max` evaluate every argument left to right (so a call in
    /// an argument runs in order) into a scratch area, then keep the first
    /// value and replace it only when a later one is strictly smaller or
    /// larger. The interpreter's ordering treats a NaN pair as equal, so an
    /// unordered comparison never replaces the value.
    fn builtin_call(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        builtin: Builtin,
        name: &str,
        args: &[Operand],
        dest_kind: Option<Kind>,
        line: usize,
    ) -> Result<(), String> {
        match builtin {
            Builtin::Abs => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`abs` with no argument"))?;
                let kind = self.kind(arg)?;
                if kind == Kind::Dynamic {
                    let site = self.next_site();
                    let int_label = format!("abs_dyn_int_{site}");
                    let float_label = format!("abs_dyn_float_{site}");
                    let fail = format!("abs_dyn_fail_{site}");
                    let int_done = format!("abs_dyn_int_done_{site}");
                    let done = format!("abs_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_INT as i32);
                    code.jcc(CC_E, &int_label);
                    code.cmp_imm32(R9, TAG_FLOAT as i32);
                    code.jcc(CC_E, &float_label);
                    code.jmp(&fail);
                    code.label(&int_label);
                    code.mov_rr(RAX, R10);
                    code.test_rr(RAX, RAX);
                    code.jcc(CC_NS, &int_done);
                    code.neg(RAX);
                    code.label(&int_done);
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_INT as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&float_label);
                    code.mov_rr(RAX, R10);
                    code.shl_imm(RAX, 1);
                    code.shr_imm(RAX, 1);
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_FLOAT as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 abs() ကိန်း လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, arg);
                match kind {
                    Kind::Int => {
                        // A sign test keeps every value but the minimum.
                        let site = self.next_site();
                        let done = format!("abs_{site}");
                        code.test_rr(RAX, RAX);
                        code.jcc(CC_NS, &done);
                        code.neg(RAX);
                        code.label(&done);
                    }
                    Kind::Float => {
                        // Clearing bit 63 of the `f64` is `f64::abs`; a shift
                        // left then right does it without a mask register.
                        code.shl_imm(RAX, 1);
                        code.shr_imm(RAX, 1);
                    }
                    // A `null` is the value model's no-line `E110` at run
                    // time, raised so a clause for `E110` catches it (8H).
                    Kind::Null => {
                        self.raise_e110_null(code, data, name);
                    }
                    // Any settled non-number raises the value model's `E110`
                    // with the call's line at run time, catchable by a clause.
                    other => {
                        let message = crate::shared::errors::builtin_error(
                            Some(line),
                            name,
                            &crate::shared::errors::number_needed_detail(other.mm_name()),
                        );
                        self.raise_static(code, data, "E110", &message);
                    }
                }
            }
            Builtin::Floor | Builtin::Ceil | Builtin::Round => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported(&format!("`{}` with no argument", name)))?;
                let kind = self.kind(arg)?;
                if kind == Kind::Null {
                    self.raise_e110_null(code, data, name);
                } else if kind == Kind::Dynamic {
                    let site = self.next_site();
                    let int_label = format!("round_dyn_int_{site}");
                    let float_label = format!("round_dyn_float_{site}");
                    let fail = format!("round_dyn_fail_{site}");
                    let ready = format!("round_dyn_ready_{site}");
                    let done = format!("round_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_INT as i32);
                    code.jcc(CC_E, &int_label);
                    code.cmp_imm32(R9, TAG_FLOAT as i32);
                    code.jcc(CC_E, &float_label);
                    code.jmp(&fail);
                    code.label(&int_label);
                    code.mov_rr(RAX, R10);
                    code.cvtsi2sd(XMM0, RAX);
                    code.jmp(&ready);
                    code.label(&float_label);
                    code.mov_rr(RAX, R10);
                    code.movq_xmm_gpr(XMM0, RAX);
                    code.label(&ready);
                    self.round_xmm0(code, builtin);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!("E110 {}() ကိန်း လိုအပ်ပါသည်၊ ", name),
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                } else if !kind.is_number() {
                    // A settled non-number raises the value model's `E110`
                    // with the call's line at run time, catchable by a clause.
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::number_needed_detail(kind.mm_name()),
                    );
                    self.raise_static(code, data, "E110", &message);
                } else {
                    self.round_call(code, data, arg, builtin)?;
                }
            }
            // `sqrt(x)` is the double's square root, and the answer is always a
            // float: an int is converted to a double first, exactly as the
            // interpreter's `as_f64` does. A negative value is the
            // interpreter's `E111`, whose sentence quotes the value itself, so
            // the runtime renders it, writes the sentence and exits 1 (a call
            // carries no line, so the line clause is left out). A NaN is not
            // negative -- `ucomisd` reports it unordered, which neither branch
            // below takes -- and its root is a NaN.
            Builtin::Sqrt => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`sqrt` with no argument"))?;
                let site = self.next_site();
                let root = format!("sqrt_root_{site}");
                match self.kind(arg)? {
                    Kind::Int => {
                        self.load(code, data, arg);
                        code.test_rr(RAX, RAX);
                        code.jcc(CC_NS, &root);
                        code.call("rt_sqrt_neg_int");
                        code.label(&root);
                        code.cvtsi2sd(XMM0, RAX);
                    }
                    Kind::Float => {
                        self.load(code, data, arg);
                        code.movq_xmm_gpr(XMM0, RAX);
                        // `ucomisd` sets CF for a smaller left side, and both
                        // CF and PF (parity) for an unordered pair.
                        code.xorpd(XMM1, XMM1);
                        code.ucomisd(XMM0, XMM1);
                        code.jcc(CC_P, &root);
                        code.jcc(CC_AE, &root);
                        code.movq_gpr_xmm(RAX, XMM0);
                        code.call("rt_sqrt_neg_float");
                        code.label(&root);
                    }
                    // A `null` is the value model's no-line `E110` at run
                    // time (8H); the raise stands until the check after the
                    // call unwinds it.
                    Kind::Null => self.raise_e110_null(code, data, name),
                    // A value whose kind is only known at run time: check the
                    // tag (int or float) and raise `E110` for anything else.
                    Kind::Dynamic => {
                        let int_label = format!("sqrt_dyn_int_{site}");
                        let float_label = format!("sqrt_dyn_float_{site}");
                        let int_root = format!("sqrt_dyn_int_root_{site}");
                        let float_root = format!("sqrt_dyn_float_root_{site}");
                        let ready = format!("sqrt_dyn_ready_{site}");
                        let fail = format!("sqrt_dyn_fail_{site}");
                        let done = format!("sqrt_dyn_done_{site}");
                        self.load_pair(code, data, arg)?;
                        code.cmp_imm32(R9, TAG_INT as i32);
                        code.jcc(CC_E, &int_label);
                        code.cmp_imm32(R9, TAG_FLOAT as i32);
                        code.jcc(CC_E, &float_label);
                        code.jmp(&fail);
                        code.label(&int_label);
                        code.mov_rr(RAX, R10);
                        code.test_rr(RAX, RAX);
                        code.jcc(CC_NS, &int_root);
                        code.call("rt_sqrt_neg_int");
                        code.label(&int_root);
                        code.cvtsi2sd(XMM0, RAX);
                        code.jmp(&ready);
                        code.label(&float_label);
                        code.mov_rr(RAX, R10);
                        code.movq_xmm_gpr(XMM0, RAX);
                        code.xorpd(XMM1, XMM1);
                        code.ucomisd(XMM0, XMM1);
                        code.jcc(CC_P, &float_root);
                        code.jcc(CC_AE, &float_root);
                        code.movq_gpr_xmm(RAX, XMM0);
                        code.call("rt_sqrt_neg_float");
                        code.label(&float_root);
                        code.jmp(&ready);
                        code.label(&fail);
                        self.raise_e110_kind(
                            code,
                            data,
                            "E110 sqrt() ကိန်း လိုအပ်ပါသည်၊ ",
                            " ရပါသည်",
                        );
                        code.mov_imm32_zero(RAX, 0);
                        code.jmp(&done);
                        code.label(&ready);
                        code.sqrtsd(XMM0, XMM0);
                        code.movq_gpr_xmm(RAX, XMM0);
                        code.label(&done);
                        return Ok(());
                    }
                    // Any settled non-number raises the value model's `E110`
                    // with the call's line at run time, catchable by a clause.
                    other => {
                        let message = crate::shared::errors::builtin_error(
                            Some(line),
                            name,
                            &crate::shared::errors::number_needed_detail(other.mm_name()),
                        );
                        self.raise_static(code, data, "E110", &message);
                    }
                }
                // A negative value never returns from the call above.
                code.sqrtsd(XMM0, XMM0);
                code.movq_gpr_xmm(RAX, XMM0);
            }
            Builtin::Len => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`len` with no argument"))?;
                let kind = self.kind(arg)?;
                self.load(code, data, arg);
                // A text's length is its cluster count, which the runtime
                // builds into a list descriptor -- `len` of a text that is not
                // a known constant (a parameter, say) needs that conversion.
                // A dynamic value carries its tag at run time, so the runtime
                // dispatches on it, and a `null` is the interpreter's no-line
                // `E110`, which the `CheckError` after the call unwinds.
                if kind == Kind::Null {
                    let message = data.intern(
                        "E110 len() စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ null ရပါသည်",
                    );
                    code.mov_data_address(RAX, message);
                    let identity = data.intern("E110");
                    code.mov_data_address(RCX, identity);
                    code.call("rt_raise_panic");
                    code.mov_imm32_zero(RAX, 0);
                } else if matches!(
                    kind,
                    Kind::Object | Kind::Bool | Kind::Int | Kind::Float | Kind::Fn
                ) {
                    let kind_name = if kind == Kind::Fn {
                        "function"
                    } else {
                        kind.mm_name()
                    };
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        "len",
                        &format!(
                            "စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်",
                            kind_name
                        ),
                    );
                    self.raise_static(code, data, "E110", &message);
                } else if kind == Kind::Dynamic {
                    // A value whose kind is only known at run time: text or a
                    // collection answers its length; any other tag raises the
                    // value model's `E110` with this call's line, catchable by
                    // a clause.
                    let site = self.next_site();
                    let seq_label = format!("len_dyn_seq_{site}");
                    let str_label = format!("len_dyn_str_{site}");
                    let fail = format!("len_dyn_fail_{site}");
                    let done = format!("len_dyn_done_{site}");
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_TUPLE as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_SET as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_DICT as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.jmp(&fail);
                    code.label(&seq_label);
                    code.load_ptr_disp32(RAX, R11, 8);
                    code.jmp(&done);
                    code.label(&str_label);
                    code.mov_rr(RAX, R11);
                    code.call("rt_clusters_list");
                    code.load_ptr_disp32(RAX, RAX, 8);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!(
                            "E110 လိုင်း {} တွင် {}() စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ ",
                            line, name
                        ),
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                } else {
                    if kind == Kind::Str {
                        code.call("rt_clusters_list");
                    }
                    code.load_ptr_disp32(RAX, RAX, 8);
                }
            }
            Builtin::Str => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`str` with no argument"))?;
                self.to_str(code, data, arg)?;
            }
            // The conversion builtins take the value's tag and word and let
            // the runtime apply the value model's rules; a failure raises the
            // canonical `E055` sentence with this call's line.
            Builtin::Int | Builtin::Float | Builtin::Bool | Builtin::Num => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported(&format!("`{}` with no argument", name)))?;
                let kind = self.kind(arg)?;
                if kind == Kind::Fn {
                    return Err(unsupported(&format!(
                        "a `{}` of a function value",
                        name
                    )));
                }
                if kind == Kind::Dynamic {
                    self.load_pair(code, data, arg)?;
                    code.mov_rr(RDI, R9);
                    code.mov_rr(RSI, R10);
                } else {
                    self.load(code, data, arg);
                    code.mov_rr(RSI, RAX);
                    let tag = kind_tag(kind).unwrap_or(TAG_NULL) as i32;
                    code.mov_imm32(RDI, tag);
                }
                code.mov_imm32(RDX, line as i32);
                let label = match builtin {
                    Builtin::Int => "rt_conv_int",
                    Builtin::Float => "rt_conv_float",
                    Builtin::Bool => "rt_conv_bool",
                    _ => "rt_conv_num",
                };
                code.call(label);
            }
            // `input(prompt)`: the prompt's descriptor in `rdi`, the answer's
            // descriptor back in `rax`.
            Builtin::Input => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`input` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စာသား လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let str_label = format!("input_dyn_str_{site}");
                    let fail = format!("input_dyn_fail_{site}");
                    let done = format!("input_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.jmp(&fail);
                    code.label(&str_label);
                    code.mov_rr(RDI, R10);
                    code.call("rt_input");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 input() စာသား လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                } else {
                    self.load(code, data, arg);
                    code.mov_rr(RDI, RAX);
                    code.call("rt_input");
                }
            }
            // `keys(d)`: the runtime already builds exactly that list for a
            // `for` loop over a dict, so the builtin is that call.
            Builtin::Keys => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`keys` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "အဘိဓာန် လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let dict_label = format!("keys_dyn_dict_{site}");
                    let fail = format!("keys_dyn_fail_{site}");
                    let done = format!("keys_dyn_done_{site}");
                    self.load(code, data, arg);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_DICT as i32);
                    code.jcc(CC_E, &dict_label);
                    code.jmp(&fail);
                    code.label(&dict_label);
                    code.mov_rr(RAX, R11);
                    code.call("rt_items_dict");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 keys() အဘိဓာန် လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, arg);
                code.call("rt_items_dict");
            }
            // `values(d)` copies each pair's value word with its own tag into
            // a fresh list, in the dict's insertion order.
            Builtin::Values => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`values` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "အဘိဓာန် လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let dict_label = format!("values_dyn_dict_{site}");
                    let fail = format!("values_dyn_fail_{site}");
                    let done = format!("values_dyn_done_{site}");
                    self.load(code, data, arg);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_DICT as i32);
                    code.jcc(CC_E, &dict_label);
                    code.jmp(&fail);
                    code.label(&dict_label);
                    code.mov_rr(RAX, R11);
                    code.call("rt_values_dict");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 values() အဘိဓာန် လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, arg);
                code.call("rt_values_dict");
            }
            // `entries(d)` is a fresh list holding one `(key, value)` tuple
            // per pair, built by the runtime with the stored tags.
            Builtin::Entries => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`entries` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "အဘိဓာန် လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let dict_label = format!("entries_dyn_dict_{site}");
                    let fail = format!("entries_dyn_fail_{site}");
                    let done = format!("entries_dyn_done_{site}");
                    self.load(code, data, arg);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_DICT as i32);
                    code.jcc(CC_E, &dict_label);
                    code.jmp(&fail);
                    code.label(&dict_label);
                    code.mov_rr(RAX, R11);
                    code.call("rt_entries_dict");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 entries() အဘိဓာန် လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, arg);
                code.call("rt_entries_dict");
            }
            // `sum(xs)`: walk the descriptor left to right, adding every
            // element as a double -- the interpreter accumulates in `f64` --
            // and answer an int through its saturating `as i64` cast, or the
            // double itself when the elements are floats.
            Builtin::Sum => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`sum` with no argument"))?;
                // A `null` is the value model's no-line `E110` at run time,
                // in that builtin's own wording (step 8H).
                if self.kind(arg)? == Kind::Null {
                    let message =
                        "E110 sum() ကိန်းများ ပါသော စုစည်းမှု လိုအပ်ပါသည်၊ null ရပါသည်";
                    self.raise_static(code, data, "E110", message);
                    return Ok(());
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag. A list, tuple or set totals at run time; other
                // kinds raise `E110`.
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "ကိန်းများ ပါသော စုစည်းမှု လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let seq_label = format!("sum_dyn_seq_{site}");
                    let fail = format!("sum_dyn_fail_{site}");
                    let done = format!("sum_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_TUPLE as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_SET as i32);
                    code.jcc(CC_E, &seq_label);
                    code.jmp(&fail);
                    code.label(&seq_label);
                    code.mov_rr(RDI, R10);
                    code.call("rt_dyn_sum");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 sum() ကိန်းများ ပါသော စုစည်းမှု လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                // A heterogeneous collection totals at run time: each tag
                // decides whether it is a number, and a non-number raises the
                // value model's `E110`.
                if self.elem_kind(arg) == Some(Kind::Dynamic) {
                    self.load(code, data, arg);
                    code.mov_rr(RDI, RAX);
                    code.call("rt_dyn_sum");
                    return Ok(());
                }
                let Some(shape) = self.elem_kind(arg) else {
                    // An empty collection: the interpreter's answer is the int 0.
                    code.mov_imm32_zero(RAX, 0);
                    return Ok(());
                };
                if !matches!(shape, Kind::Int | Kind::Float) {
                    return Err(unsupported(&format!(
                        "`sum` of a collection of {}",
                        shape.name()
                    )));
                }
                let site = self.next_site();
                let loop_label = format!("sum_loop_{site}");
                let done_label = format!("sum_done_{site}");
                self.load(code, data, arg);
                // `r10` is the descriptor, `r11` its length, `rcx` the index.
                code.mov_rr(R10, RAX);
                code.load_ptr_disp32(R11, RAX, 8);
                code.mov_imm32_zero(RCX, 0);
                code.xorpd(XMM0, XMM0);
                code.label(&loop_label);
                code.cmp_rr(RCX, R11);
                code.jcc(CC_AE, &done_label);
                // The element word of item `i` is at `base + 24 + 16 * i`.
                code.mov_rr(RDX, RCX);
                code.shl_imm(RDX, 4);
                code.add_imm8(RDX, 24);
                code.add_rr(RDX, R10);
                code.load_ptr(RAX, RDX);
                if shape == Kind::Float {
                    code.movq_xmm_gpr(XMM1, RAX);
                } else {
                    code.cvtsi2sd(XMM1, RAX);
                }
                code.addsd(XMM0, XMM1);
                code.inc(RCX);
                code.jmp(&loop_label);
                code.label(&done_label);
                if shape == Kind::Float {
                    code.movq_gpr_xmm(RAX, XMM0);
                } else {
                    self.float_to_int(code);
                }
            }
            // `slice(xs, start[, end])`: the runtime clamps both ends, copies
            // the selected `{ tag, word }` pairs into a fresh list and answers
            // it. The end defaults to the descriptor's length, which the
            // runtime would clamp to anyway, but passing it keeps the helper's
            // calling convention one shape.
            Builtin::Slice => {
                let slice_skip = format!("slice_index_skip_{}", self.next_site());
                let base = args
                    .first()
                    .ok_or_else(|| unsupported("`slice` with no argument"))?;
                let start = args
                    .get(1)
                    .ok_or_else(|| unsupported("`slice` with no start"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(base)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A settled index that is not an int, float or dynamic raises
                // the value model's `E048` at run time with the call's line.
                if self.index_kind_refused(code, data, start, line, false)?
                    || match args.get(2) {
                        Some(end) => self.index_kind_refused(code, data, end, line, false)?,
                        None => false,
                    }
                {
                    return Ok(());
                }
                // A value whose collection kind is only known at run time:
                // dispatch on its tag. Text slices its clusters, a list,
                // tuple, set or dict slices its elements, and every other
                // kind raises `E110`.
                if self.kind(base)? == Kind::Dynamic {
                    let site = self.next_site();
                    let str_label = format!("slice_dyn_str_{site}");
                    let seq_label = format!("slice_dyn_seq_{site}");
                    let fail = format!("slice_dyn_fail_{site}");
                    let done = format!("slice_dyn_done_{site}");
                    self.load_pair(code, data, base)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_TUPLE as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_SET as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_DICT as i32);
                    code.jcc(CC_E, &seq_label);
                    code.jmp(&fail);

                    code.label(&str_label);
                    code.mov_rr(RAX, R10);
                    code.call("rt_clusters_list");
                    code.mov_rr(R11, RAX);
                    self.load_int_index(code, data, start, line, Some(&slice_skip))?;
                    code.mov_rr(RCX, RAX);
                    match args.get(2) {
                        Some(end) => {
                            self.load_int_index(code, data, end, line, Some(&slice_skip))?;
                            code.mov_rr(RDX, RAX);
                        }
                        None => code.load_ptr_disp32(RDX, R11, 8),
                    }
                    code.mov_rr(RAX, R11);
                    code.call("rt_slice_seq");
                    let empty = data.intern("");
                    code.mov_rr(R11, RAX);
                    code.mov_data_address(RDX, empty);
                    code.mov_rr(RAX, R11);
                    code.call("rt_join_seq");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_STR as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);

                    code.label(&seq_label);
                    code.mov_rr(R11, R10);
                    self.load_int_index(code, data, start, line, Some(&slice_skip))?;
                    code.mov_rr(RCX, RAX);
                    match args.get(2) {
                        Some(end) => {
                            self.load_int_index(code, data, end, line, Some(&slice_skip))?;
                            code.mov_rr(RDX, RAX);
                        }
                        None => code.load_ptr_disp32(RDX, R11, 8),
                    }
                    code.mov_rr(RAX, R11);
                    code.call("rt_slice_seq");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);

                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 slice() စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    code.label(&slice_skip);
                    return Ok(());
                }
                let text = self.kind(base)? == Kind::Str;
                self.load(code, data, base);
                // A text slices its clusters: the list is sliced like any
                // sequence, then joined back with nothing between the pieces.
                if text {
                    code.call("rt_clusters_list");
                }
                code.mov_rr(R11, RAX);
                self.load_int_index(code, data, start, line, Some(&slice_skip))?;
                code.mov_rr(RCX, RAX);
                match args.get(2) {
                    Some(end) => {
                        self.load_int_index(code, data, end, line, Some(&slice_skip))?;
                        code.mov_rr(RDX, RAX);
                    }
                    None => code.load_ptr_disp32(RDX, R11, 8),
                }
                code.mov_rr(RAX, R11);
                code.call("rt_slice_seq");
                if text {
                    let empty = data.intern("");
                    code.mov_rr(R11, RAX);
                    code.mov_data_address(RDX, empty);
                    code.mov_rr(RAX, R11);
                    code.call("rt_join_seq");
                }
                code.label(&slice_skip);
            }
            // `contains(hay, needle)`: over text it is a byte scan for the
            // needle's bytes, which is what the interpreter's `str::contains`
            // does; over a collection it scans the stored `{ tag, word }` pairs
            // (a dict, its key half) with the runtime's own equality, so a
            // heterogeneous collection answers by each element's own tag.
            Builtin::Contains => {
                let hay = args
                    .first()
                    .ok_or_else(|| unsupported("`contains` with no value"))?;
                let needle = args
                    .get(1)
                    .ok_or_else(|| unsupported("`contains` with no needle"))?;
                let kind = self.kind(hay)?;
                let needle_dynamic = self.kind(needle)? == Kind::Dynamic;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if kind == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::contains_haystack_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if kind == Kind::Dynamic {
                    // The haystack's tag decides the rule: text scans its
                    // bytes (the needle must be text), a collection compares
                    // by equality, a dict looks for the key; anything else is
                    // the value model's `E110`.
                    let site = self.next_site();
                    let str_label = format!("contains_str_{site}");
                    let seq_label = format!("contains_seq_{site}");
                    let dict_label = format!("contains_dict_{site}");
                    let fail_hay = format!("contains_fail_hay_{site}");
                    let fail_needle = format!("contains_fail_needle_{site}");
                    let done = format!("contains_done_{site}");
                    self.load_pair(code, data, hay)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.cmp_imm32(R9, TAG_DICT as i32);
                    code.jcc(CC_E, &dict_label);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_TUPLE as i32);
                    code.jcc(CC_E, &seq_label);
                    code.cmp_imm32(R9, TAG_SET as i32);
                    code.jcc(CC_E, &seq_label);
                    code.jmp(&fail_hay);

                    code.label(&str_label);
                    code.mov_rr(R8, R10);
                    if needle_dynamic {
                        self.load_pair(code, data, needle)?;
                        code.cmp_imm32(R9, TAG_STR as i32);
                        code.jcc(CC_NE, &fail_needle);
                        code.mov_rr(RDX, R10);
                        code.mov_rr(RAX, R8);
                        code.call("rt_contains_str");
                        code.jmp(&done);
                    } else {
                        let needle_kind = self.kind(needle)?;
                        if needle_kind == Kind::Str {
                            self.load(code, data, needle);
                            code.mov_rr(RDX, RAX);
                            code.mov_rr(RAX, R8);
                            code.call("rt_contains_str");
                            code.jmp(&done);
                        } else {
                            code.mov_imm32(R9, needle_kind.tag() as i32);
                            code.jmp(&fail_needle);
                        }
                    }

                    code.label(&seq_label);
                    code.mov_rr(R8, R10);
                    self.load_tagged(code, data, needle)?;
                    code.mov_rr(RSI, RDI);
                    code.mov_rr(RAX, R8);
                    code.call("rt_contains_seq");
                    code.jmp(&done);

                    code.label(&dict_label);
                    code.mov_rr(R8, R10);
                    self.load_tagged(code, data, needle)?;
                    code.mov_rr(RSI, RDI);
                    code.mov_rr(RAX, R8);
                    code.call("rt_contains_dict");
                    code.jmp(&done);

                    code.label(&fail_hay);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!(
                            "E110 {}() ပထမ အချက်သည် စာသား သို့မဟုတ် စုစည်းမှု ဖြစ်ရပါမည်၊ ",
                            name
                        ),
                        " ရပါသည်",
                    );
                    code.jmp(&done);
                    code.label(&fail_needle);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!("E110 {}() ရှာဖွေမည့် စာသား လိုအပ်ပါသည်၊ ", name),
                        " ရပါသည်",
                    );
                    code.label(&done);
                } else {
                    self.load(code, data, hay);
                    code.mov_rr(R8, RAX);
                    if kind == Kind::Str {
                        if needle_dynamic {
                            // The needle's tag decides whether it is text; a
                            // non-text needle is the value model's `E110`.
                            let site = self.next_site();
                            let fail = format!("contains_fail_{site}");
                            let done = format!("contains_done_{site}");
                            self.load_pair(code, data, needle)?;
                            code.cmp_imm32(R9, TAG_STR as i32);
                            code.jcc(CC_NE, &fail);
                            code.mov_rr(RDX, R10);
                            code.mov_rr(RAX, R8);
                            code.call("rt_contains_str");
                            code.jmp(&done);
                            code.label(&fail);
                            self.raise_e110_kind(
                                code,
                                data,
                                &format!("E110 {}() ရှာဖွေမည့် စာသား လိုအပ်ပါသည်၊ ", name),
                                " ရပါသည်",
                            );
                            code.label(&done);
                        } else {
                            self.load(code, data, needle);
                            code.mov_rr(RDX, RAX);
                            code.mov_rr(RAX, R8);
                            code.call("rt_contains_str");
                        }
                    } else {
                        self.load_tagged(code, data, needle)?;
                        // The equality helper wants the right tag in `rsi` as well.
                        code.mov_rr(RSI, RDI);
                        code.mov_rr(RAX, R8);
                        code.call(match kind {
                            Kind::Dict => "rt_contains_dict",
                            _ => "rt_contains_seq",
                        });
                    }
                }
            }
            // `join(xs, sep)`: the runtime walks the descriptor and spells each
            // element by its stored tag -- an int, float, bool or string, the
            // same spellings `print` uses -- joining them with the separator,
            // so a heterogeneous collection joins too. Both kinds are settled
            // by `analyze`.
            Builtin::Join => {
                let coll = args
                    .first()
                    .ok_or_else(|| unsupported("`join` with no collection"))?;
                let sep = args
                    .get(1)
                    .ok_or_else(|| unsupported("`join` with no separator"))?;
                let coll_dynamic = self.kind(coll)? == Kind::Dynamic;
                let sep_dynamic = self.kind(sep)? == Kind::Dynamic;
                // A settled object separator raises the value model's `E110`
                // with the call line at run time, before the collection is
                // checked, exactly as the value model checks it.
                if self.kind(sep)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::join_separator_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A settled object collection with a settled text separator
                // raises the value model's `E110` with the call line at run
                // time, catchable by a clause. A run-time separator is checked
                // first, so that case keeps the dynamic dispatch below.
                if self.kind(coll)? == Kind::Object && self.kind(sep)? == Kind::Str {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::join_collection_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if !coll_dynamic && !sep_dynamic {
                    self.load(code, data, coll);
                    code.mov_rr(R11, RAX);
                    self.load(code, data, sep);
                    code.mov_rr(RDX, RAX);
                    code.mov_rr(RAX, R11);
                    code.call("rt_join_seq");
                } else {
                    // A run-time separator must be text and a run-time
                    // collection must be a list, tuple or set; the value model
                    // checks the separator first, and writes one `E110` each.
                    let site = self.next_site();
                    let fail_sep = format!("join_fail_sep_{site}");
                    let fail_coll = format!("join_fail_coll_{site}");
                    let ok = format!("join_ok_{site}");
                    let done = format!("join_done_{site}");
                    let area = 32u32;
                    code.sub_rsp(area);
                    if coll_dynamic {
                        self.load_pair(code, data, coll)?;
                        code.store_rsp(0, R9);
                        code.store_rsp(8, R10);
                    } else {
                        let coll_kind = self.kind(coll)?;
                        self.load(code, data, coll);
                        code.store_rsp(8, RAX);
                        code.mov_imm32(RAX, coll_kind.tag() as i32);
                        code.store_rsp(0, RAX);
                    }
                    if sep_dynamic {
                        self.load_pair(code, data, sep)?;
                        code.cmp_imm32(R9, TAG_STR as i32);
                        code.jcc(CC_NE, &fail_sep);
                        code.store_rsp(16, R10);
                    } else {
                        self.load(code, data, sep);
                        code.store_rsp(16, RAX);
                    }
                    code.load_rsp(RAX, 0);
                    code.cmp_imm32(RAX, TAG_LIST as i32);
                    code.jcc(CC_E, &ok);
                    code.cmp_imm32(RAX, TAG_TUPLE as i32);
                    code.jcc(CC_E, &ok);
                    code.cmp_imm32(RAX, TAG_SET as i32);
                    code.jcc(CC_E, &ok);
                    code.mov_rr(R9, RAX);
                    code.jmp(&fail_coll);
                    code.label(&ok);
                    code.load_rsp(RAX, 8);
                    code.load_rsp(RDX, 16);
                    code.add_rsp(area);
                    code.call("rt_join_seq");
                    code.jmp(&done);
                    code.label(&fail_sep);
                    code.add_rsp(area);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!("E110 {}() ခွဲခြားမည့် စာသား လိုအပ်ပါသည်၊ ", name),
                        " ရပါသည်",
                    );
                    code.jmp(&done);
                    code.label(&fail_coll);
                    code.add_rsp(area);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!("E110 {}() ပထမ အချက်သည် စုစည်းမှု ဖြစ်ရပါမည်၊ ", name),
                        " ရပါသည်",
                    );
                    code.label(&done);
                }
            }
            // `split(text, sep)`: the runtime scans for the separator's bytes
            // and builds one string per piece, exactly the interpreter's
            // `str::split`. An empty separator would split into grapheme
            // clusters, which needs the syllable table: a literal one is
            // refused here, and the runtime ends with a documented `E177` for
            // one that only turns out empty when the program runs.
            Builtin::Split => {
                let text = args
                    .first()
                    .ok_or_else(|| unsupported("`split` with no text"))?;
                let sep = args
                    .get(1)
                    .ok_or_else(|| unsupported("`split` with no separator"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(text)? == Kind::Object || self.kind(sep)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::SPLIT_PAIR_NEEDED,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // An empty separator splits into grapheme clusters, which the
                // runtime builds through `rt_clusters_list`; the literal case
                // needs no special handling any more.
                let mut dynamic = false;
                for arg in [text, sep] {
                    if self.kind(arg)? == Kind::Dynamic {
                        dynamic = true;
                    }
                }
                if !dynamic {
                    self.load(code, data, text);
                    code.mov_rr(R11, RAX);
                    self.load(code, data, sep);
                    code.mov_rr(RDX, RAX);
                    code.mov_rr(RAX, R11);
                    code.call("rt_split_str");
                } else {
                    // Both arguments must be text at run time; the value model
                    // matches the pair together and writes one `E110`.
                    let site = self.next_site();
                    let fail = format!("split_fail_{site}");
                    let done = format!("split_done_{site}");
                    let area = 32u32;
                    code.sub_rsp(area);
                    for (position, arg) in [text, sep].iter().enumerate() {
                        if self.kind(arg)? == Kind::Dynamic {
                            self.load_pair(code, data, arg)?;
                            code.cmp_imm32(R9, TAG_STR as i32);
                            code.jcc(CC_NE, &fail);
                            code.store_rsp((position * 8) as u8, R10);
                        } else {
                            self.load(code, data, arg);
                            code.store_rsp32((position * 8) as i32, RAX);
                        }
                    }
                    code.load_rsp(RAX, 0);
                    code.load_rsp(RDX, 8);
                    code.add_rsp(area);
                    code.call("rt_split_str");
                    code.jmp(&done);
                    code.label(&fail);
                    code.add_rsp(area);
                    self.raise_static(
                        code,
                        data,
                        "E110",
                        &format!(
                            "E110 {}() {}",
                            name,
                            crate::shared::errors::SPLIT_PAIR_NEEDED
                        ),
                    );
                    code.label(&done);
                }
            }
            // `starts_with(text, part)` / `ends_with(text, part)`: the runtime
            // compares the part's bytes with the text's at offset 0 or at
            // `len(text) - len(part)`, which is the interpreter's
            // `str::starts_with`/`str::ends_with`. A part longer than the text
            // answers `False`, and an empty part `True`. Both kinds are
            // settled by `analyze`.
            Builtin::StartsWith | Builtin::EndsWith => {
                let text = args
                    .first()
                    .ok_or_else(|| unsupported("`starts_with` with no text"))?;
                let part = args
                    .get(1)
                    .ok_or_else(|| unsupported("`starts_with` with no part"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(text)? == Kind::Object || self.kind(part)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::TEXT_PAIR_NEEDED,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                let routine = match builtin {
                    Builtin::StartsWith => "rt_starts_str",
                    _ => "rt_ends_str",
                };
                let text_dynamic = self.kind(text)? == Kind::Dynamic;
                let part_dynamic = self.kind(part)? == Kind::Dynamic;
                if !text_dynamic && !part_dynamic {
                    self.load(code, data, text);
                    code.mov_rr(R11, RAX);
                    self.load(code, data, part);
                    code.mov_rr(RDX, RAX);
                    code.mov_rr(RAX, R11);
                    code.call(routine);
                } else {
                    // Both run-time values have to be text: the value model
                    // matches the pair together and writes one `E110`.
                    let site = self.next_site();
                    let fail = format!("text_pair_fail_{site}");
                    let done = format!("text_pair_done_{site}");
                    if text_dynamic {
                        self.load_pair(code, data, text)?;
                        code.cmp_imm32(R9, TAG_STR as i32);
                        code.jcc(CC_NE, &fail);
                        code.mov_rr(R8, R10);
                    } else {
                        self.load(code, data, text);
                        code.mov_rr(R8, RAX);
                    }
                    if part_dynamic {
                        self.load_pair(code, data, part)?;
                        code.cmp_imm32(R9, TAG_STR as i32);
                        code.jcc(CC_NE, &fail);
                        code.mov_rr(RDX, R10);
                    } else {
                        self.load(code, data, part);
                        code.mov_rr(RDX, RAX);
                    }
                    code.mov_rr(RAX, R8);
                    code.call(routine);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_static(
                        code,
                        data,
                        "E110",
                        &format!(
                            "E110 {}() {}",
                            name,
                            crate::shared::errors::TEXT_PAIR_NEEDED
                        ),
                    );
                    code.label(&done);
                }
            }
            // `replace(text, from, to)`: the runtime counts the non-overlapping
            // occurrences of `from`, allocates the exact result and copies the
            // pieces around each replacement -- the interpreter's
            // `str::replace`. An empty `from` answers the text itself. All
            // three kinds are settled by `analyze`.
            Builtin::Replace => {
                let text = args
                    .first()
                    .ok_or_else(|| unsupported("`replace` with no text"))?;
                let from = args
                    .get(1)
                    .ok_or_else(|| unsupported("`replace` with nothing to find"))?;
                let to = args
                    .get(2)
                    .ok_or_else(|| unsupported("`replace` with nothing to put in"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(text)? == Kind::Object
                    || self.kind(from)? == Kind::Object
                    || self.kind(to)? == Kind::Object
                {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::REPLACE_TEXT_NEEDED,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                let mut dynamic = false;
                for arg in [text, from, to] {
                    if self.kind(arg)? == Kind::Dynamic {
                        dynamic = true;
                    }
                }
                if dynamic {
                    // All three have to be text at run time; the value model
                    // matches the triple together and writes one `E110`.
                    let site = self.next_site();
                    let fail = format!("replace_fail_{site}");
                    let done = format!("replace_done_{site}");
                    let area = 32u32;
                    code.sub_rsp(area);
                    for (position, arg) in [text, from, to].iter().enumerate() {
                        if self.kind(arg)? == Kind::Dynamic {
                            self.load_pair(code, data, arg)?;
                            code.cmp_imm32(R9, TAG_STR as i32);
                            code.jcc(CC_NE, &fail);
                            code.store_rsp((position * 8) as u8, R10);
                        } else {
                            self.load(code, data, arg);
                            code.store_rsp32((position * 8) as i32, RAX);
                        }
                    }
                    code.load_rsp(RAX, 0);
                    code.load_rsp(RDX, 8);
                    code.load_rsp(RCX, 16);
                    code.add_rsp(area);
                    code.call("rt_replace_str");
                    code.jmp(&done);
                    code.label(&fail);
                    code.add_rsp(area);
                    self.raise_static(
                        code,
                        data,
                        "E110",
                        &format!(
                            "E110 {}() {}",
                            name,
                            crate::shared::errors::REPLACE_TEXT_NEEDED
                        ),
                    );
                    code.label(&done);
                } else {
                    self.load(code, data, text);
                    code.mov_rr(R11, RAX);
                    self.load(code, data, from);
                    code.mov_rr(RDX, RAX);
                    self.load(code, data, to);
                    code.mov_rr(RCX, RAX);
                    code.mov_rr(RAX, R11);
                    code.call("rt_replace_str");
                }
            }
            // `enumerate(xs)`: the runtime builds one `(index, value)` tuple per
            // element, copying each element's stored tag, and answers the list
            // of them. `analyze` has already refused a string, whose clusters
            // would need the Unicode tables.
            // `trim(x)`: the runtime walks the bytes from both ends, drops
            // every `char::is_whitespace` scalar it meets and answers a fresh
            // string (`rt_trim_str`), which is the interpreter's `str::trim`.
            Builtin::Trim => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`trim` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စာသား လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let str_label = format!("trim_dyn_str_{site}");
                    let fail = format!("trim_dyn_fail_{site}");
                    let done = format!("trim_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.jmp(&fail);
                    code.label(&str_label);
                    code.mov_rr(RAX, R10);
                    code.call("rt_trim_str");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 trim() စာသား လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                } else {
                    self.load(code, data, arg);
                    code.call("rt_trim_str");
                }
            }
            // `upper(t)`: the runtime replaces every UTF-8 scalar with its
            // uppercase mapping from a table generated from
            // `char::to_uppercase` -- the mapping `str::to_uppercase` applies
            // -- and answers a fresh arena string (`rt_upper_str`).
            Builtin::Upper => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`upper` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စာသား လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let str_label = format!("upper_dyn_str_{site}");
                    let fail = format!("upper_dyn_fail_{site}");
                    let done = format!("upper_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.jmp(&fail);
                    code.label(&str_label);
                    code.mov_rr(RAX, R10);
                    code.call("rt_upper_str");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 upper() စာသား လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                } else {
                    self.load(code, data, arg);
                    code.call("rt_upper_str");
                }
            }
            // `lower(t)`: the same table, plus Unicode's `Final_Sigma` rule --
            // a word-final capital sigma becomes `ς` -- which the runtime
            // decides from the text around each sigma (`rt_lower_str`).
            Builtin::Lower => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`lower` with no argument"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(arg)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စာသား လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if self.kind(arg)? == Kind::Dynamic {
                    let site = self.next_site();
                    let str_label = format!("lower_dyn_str_{site}");
                    let fail = format!("lower_dyn_fail_{site}");
                    let done = format!("lower_dyn_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &str_label);
                    code.jmp(&fail);
                    code.label(&str_label);
                    code.mov_rr(RAX, R10);
                    code.call("rt_lower_str");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 lower() စာသား လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                } else {
                    self.load(code, data, arg);
                    code.call("rt_lower_str");
                }
            }
            Builtin::Enumerate => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`enumerate` with no argument"))?;
                let kind = self.kind(arg)?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if kind == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စုစည်းမှု သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                if kind == Kind::Dynamic {
                    // Text enumerates its clusters; a list, tuple or set
                    // enumerates its elements; anything else is the value
                    // model's `E110`.
                    let site = self.next_site();
                    let text_label = format!("enumerate_text_{site}");
                    let coll_label = format!("enumerate_coll_{site}");
                    let fail = format!("enumerate_fail_{site}");
                    let done = format!("enumerate_done_{site}");
                    self.load_pair(code, data, arg)?;
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &text_label);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &coll_label);
                    code.cmp_imm32(R9, TAG_TUPLE as i32);
                    code.jcc(CC_E, &coll_label);
                    code.cmp_imm32(R9, TAG_SET as i32);
                    code.jcc(CC_E, &coll_label);
                    code.jmp(&fail);
                    code.label(&text_label);
                    code.mov_rr(RAX, R10);
                    code.call("rt_clusters_list");
                    code.call("rt_enumerate_seq");
                    code.jmp(&done);
                    code.label(&coll_label);
                    code.mov_rr(RAX, R10);
                    code.call("rt_enumerate_seq");
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!(
                            "E110 {}() စုစည်းမှု သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ ",
                            name
                        ),
                        " ရပါသည်",
                    );
                    code.label(&done);
                } else {
                    let text = kind == Kind::Str;
                    self.load(code, data, arg);
                    if text {
                        code.call("rt_clusters_list");
                    }
                    code.call("rt_enumerate_seq");
                }
            }
            // `find(text, needle)` / `index_of`: the runtime finds the needle's
            // bytes and answers the cluster index of the text before them, or
            // -1 -- the interpreter's `text::find`, not `str::find`.
            Builtin::Find => {
                let text = args
                    .first()
                    .ok_or_else(|| unsupported("`find` with no text"))?;
                let needle = args
                    .get(1)
                    .ok_or_else(|| unsupported("`find` with no needle"))?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(text)? == Kind::Object || self.kind(needle)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "ရှာဖွေမည့် စာသား နှင့် ရှာရမည့် စာသား နှစ်ခု လိုအပ်ပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                let text_dynamic = self.kind(text)? == Kind::Dynamic;
                let needle_dynamic = self.kind(needle)? == Kind::Dynamic;
                if !text_dynamic && !needle_dynamic {
                    self.load(code, data, text);
                    code.mov_rr(R11, RAX);
                    self.load(code, data, needle);
                    code.mov_rr(RDX, RAX);
                    code.mov_rr(RAX, R11);
                    code.call("rt_find_str");
                } else {
                    // Both arguments must be text at run time; the value model
                    // matches the pair together and writes one `E110`.
                    let site = self.next_site();
                    let fail = format!("find_fail_{site}");
                    let done = format!("find_done_{site}");
                    let area = 32u32;
                    code.sub_rsp(area);
                    for (position, arg) in [text, needle].iter().enumerate() {
                        if self.kind(arg)? == Kind::Dynamic {
                            self.load_pair(code, data, arg)?;
                            code.cmp_imm32(R9, TAG_STR as i32);
                            code.jcc(CC_NE, &fail);
                            code.store_rsp32((position * 8) as i32, R10);
                        } else {
                            self.load(code, data, arg);
                            code.store_rsp32((position * 8) as i32, RAX);
                        }
                    }
                    code.load_rsp32(RAX, 0);
                    code.load_rsp32(RDX, 8);
                    code.add_rsp(area);
                    code.call("rt_find_str");
                    code.jmp(&done);
                    code.label(&fail);
                    code.add_rsp(area);
                    self.raise_static(
                        code,
                        data,
                        "E110",
                        &format!(
                            "E110 {}() ရှာဖွေမည့် စာသား နှင့် ရှာရမည့် စာသား နှစ်ခု လိုအပ်ပါသည်",
                            name
                        ),
                    );
                    code.label(&done);
                }
            }
            // `push`/`append`: the runtime's indexed write with the index set
            // to the current length is exactly "append at the end", and it
            // answers a fresh descriptor. That descriptor replaces what the
            // variable holds -- the interpreter's value semantics, where a
            // second binding keeps its own contents -- and the new length is
            // what the builtin returns.
            Builtin::Push => {
                let base = args
                    .first()
                    .ok_or_else(|| unsupported("`push` with no argument"))?;
                let value = args
                    .get(1)
                    .ok_or_else(|| unsupported("`push` with no value"))?;
                // The first argument is not a variable: the call raises the
                // value model's `E110` with the call line at run time, and a
                // clause for `E110` catches it.
                let Operand::Var(var) = base else {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::PUSH_NEEDS_LIST_VARIABLE,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                };
                let value_kind = self.kind(value)?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(base)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::list_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag. Only a list can be pushed to; other tags raise
                // `E110`.
                if self.kind(base)? == Kind::Dynamic {
                    let site = self.next_site();
                    let list_label = format!("push_dyn_list_{site}");
                    let fail = format!("push_dyn_fail_{site}");
                    let done = format!("push_dyn_done_{site}");
                    self.load(code, data, base);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &list_label);
                    code.jmp(&fail);
                    code.label(&list_label);
                    code.load_ptr_disp32(RCX, R11, 8);
                    if value_kind == Kind::Dynamic {
                        self.load_tagged(code, data, value)?;
                    } else {
                        self.load(code, data, value);
                        code.mov_rr(RDX, RAX);
                        code.mov_imm32(RDI, value_kind.tag() as i32);
                    }
                    code.mov_imm32_zero(R8, 0);
                    code.mov_rr(RAX, R11);
                    code.call("rt_store_seq");
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R8, R10, 8);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R10);
                    code.call("rt_pair_make");
                    let slot = self.var_slots[var];
                    code.store(slot, RAX);
                    code.mov_rr(RAX, R8);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 push() စာရင်း လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, base);
                code.mov_rr(R11, RAX);
                // `rcx` is the index: the descriptor's length word, so the
                // write lands just past the last element.
                code.load_ptr_disp32(RCX, RAX, 8);
                if value_kind == Kind::Dynamic {
                    self.load_tagged(code, data, value)?;
                } else {
                    self.load(code, data, value);
                    code.mov_rr(RDX, RAX);
                    code.mov_imm32(RDI, value_kind.tag() as i32);
                }
                // The index is never out of range, so no `E049` line is read.
                code.mov_imm32_zero(R8, 0);
                code.mov_rr(RAX, R11);
                code.call("rt_store_seq");
                let slot = self.var_slots[var];
                code.store(slot, RAX);
                code.load_ptr_disp32(RAX, RAX, 8);
            }
            // `pop`: the runtime copies the list without its last element
            // (answering the copy in `rax` and the dropped word in `rdx`), so
            // the binding takes the copy and the popped value is the result.
            // An empty list is the interpreter's `E110` panic.
            Builtin::Pop => {
                let base = args
                    .first()
                    .ok_or_else(|| unsupported("`pop` with no argument"))?;
                // The first argument is not a variable: the call raises the
                // value model's `E110` with the call line at run time, and a
                // clause for `E110` catches it.
                let Operand::Var(var) = base else {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::PUSH_NEEDS_LIST_VARIABLE,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                };
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(base)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::list_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag. Only a list can be popped; other tags raise
                // `E110`.
                if self.kind(base)? == Kind::Dynamic {
                    let site = self.next_site();
                    let list_label = format!("pop_dyn_list_{site}");
                    let fail = format!("pop_dyn_fail_{site}");
                    let done = format!("pop_dyn_done_{site}");
                    self.load(code, data, base);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &list_label);
                    code.jmp(&fail);
                    code.label(&list_label);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pop_seq");
                    code.mov_rr(R10, RAX);
                    code.push(R10);
                    if dest_kind == Some(Kind::Dynamic) {
                        code.mov_rr(RAX, RDX);
                        code.mov_rr(RDI, RCX);
                        code.call("rt_pair_make");
                    } else {
                        code.mov_rr(RAX, RDX);
                    }
                    code.push(RAX);
                    code.pop(R11);
                    code.pop(R10);
                    code.push(R11);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R10);
                    code.call("rt_pair_make");
                    let slot = self.var_slots[var];
                    code.store(slot, RAX);
                    code.pop(RAX);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 pop() စာရင်း လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, base);
                code.call("rt_pop_seq");
                let slot = self.var_slots[var];
                code.store(slot, RAX);
                if dest_kind == Some(Kind::Dynamic) {
                    // A heterogeneous list keeps the dropped element's tag:
                    // the runtime leaves it in `rcx`, so the answer is a
                    // fresh `{ tag, word }` pair like any other dynamic read.
                    code.mov_rr(RAX, RDX);
                    code.mov_rr(RDI, RCX);
                    code.call("rt_pair_make");
                } else {
                    code.mov_rr(RAX, RDX);
                }
            }
            // `insert`: the runtime copies the list with `at` shifted by one
            // and the value written into the gap; the binding takes the copy
            // and the new length (its second word) is the result.
            Builtin::Insert => {
                let base = args
                    .first()
                    .ok_or_else(|| unsupported("`insert` with no argument"))?;
                let index = args
                    .get(1)
                    .ok_or_else(|| unsupported("`insert` with no index"))?;
                let value = args
                    .get(2)
                    .ok_or_else(|| unsupported("`insert` with no value"))?;
                // The first argument is not a variable: the call raises the
                // value model's `E110` with the call line at run time, and a
                // clause for `E110` catches it.
                let Operand::Var(var) = base else {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::PUSH_NEEDS_LIST_VARIABLE,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                };
                let value_kind = self.kind(value)?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(base)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::list_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A settled index that is not an int, float or dynamic raises
                // the value model's `E048` at run time with the call's line.
                if self.index_kind_refused(code, data, index, line, false)? {
                    return Ok(());
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag. Only a list can be inserted into; other tags
                // raise `E110`.
                if self.kind(base)? == Kind::Dynamic {
                    let site = self.next_site();
                    let list_label = format!("insert_dyn_list_{site}");
                    let index_skip = format!("insert_dyn_index_skip_{site}");
                    let fail = format!("insert_dyn_fail_{site}");
                    let done = format!("insert_dyn_done_{site}");
                    self.load(code, data, base);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &list_label);
                    code.jmp(&fail);
                    code.label(&list_label);
                    self.load_int_index(code, data, index, line, Some(&index_skip))?;
                    code.mov_rr(RCX, RAX);
                    if value_kind == Kind::Dynamic {
                        self.load_tagged(code, data, value)?;
                    } else {
                        self.load(code, data, value);
                        code.mov_rr(RDX, RAX);
                        code.mov_imm32(RDI, value_kind.tag() as i32);
                    }
                    code.mov_rr(RAX, R11);
                    code.call("rt_insert_seq");
                    code.mov_rr(R10, RAX);
                    code.push(R10);
                    code.load_ptr_disp32(RAX, R10, 8);
                    code.push(RAX);
                    code.mov_rr(RCX, 4);
                    code.load_ptr_disp32(RAX, RCX, 8);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.call("rt_pair_make");
                    let slot = self.var_slots[var];
                    code.store(slot, RAX);
                    code.mov_rr(RCX, 4);
                    code.load_ptr_disp32(RAX, RCX, 0);
                    code.add_imm8(4, 16);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 insert() စာရင်း လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    code.label(&index_skip);
                    return Ok(());
                }
                let insert_skip = format!("insert_index_skip_{}", self.next_site());
                self.load(code, data, base);
                code.mov_rr(R11, RAX);
                self.load_int_index(code, data, index, line, Some(&insert_skip))?;
                code.mov_rr(RCX, RAX);
                if value_kind == Kind::Dynamic {
                    self.load_tagged(code, data, value)?;
                } else {
                    self.load(code, data, value);
                    code.mov_rr(RDX, RAX);
                    code.mov_imm32(RDI, value_kind.tag() as i32);
                }
                code.mov_rr(RAX, R11);
                code.call("rt_insert_seq");
                let slot = self.var_slots[var];
                code.store(slot, RAX);
                code.load_ptr_disp32(RAX, RAX, 8);
                code.label(&insert_skip);
            }
            // `remove`: the runtime copies the list without the element at
            // `at` and answers that element word in `rdx`.
            Builtin::Remove => {
                let base = args
                    .first()
                    .ok_or_else(|| unsupported("`remove` with no argument"))?;
                let index = args
                    .get(1)
                    .ok_or_else(|| unsupported("`remove` with no index"))?;
                // The first argument is not a variable: the call raises the
                // value model's `E110` with the call line at run time, and a
                // clause for `E110` catches it.
                let Operand::Var(var) = base else {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::PUSH_NEEDS_LIST_VARIABLE,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                };
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(base)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::list_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A settled index that is not an int, float or dynamic raises
                // the value model's `E048` at run time with the call's line.
                if self.index_kind_refused(code, data, index, line, false)? {
                    return Ok(());
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag. Only a list can be removed from; other tags raise
                // `E110`.
                if self.kind(base)? == Kind::Dynamic {
                    let site = self.next_site();
                    let list_label = format!("remove_dyn_list_{site}");
                    let index_skip = format!("remove_dyn_index_skip_{site}");
                    let fail = format!("remove_dyn_fail_{site}");
                    let done = format!("remove_dyn_done_{site}");
                    self.load(code, data, base);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &list_label);
                    code.jmp(&fail);
                    code.label(&list_label);
                    self.load_int_index(code, data, index, line, Some(&index_skip))?;
                    code.mov_rr(RCX, RAX);
                    code.mov_rr(RAX, R11);
                    code.call("rt_remove_seq");
                    code.mov_rr(R10, RAX);
                    code.push(R10);
                    if dest_kind == Some(Kind::Dynamic) {
                        code.mov_rr(RAX, RDX);
                        code.mov_rr(RDI, RCX);
                        code.call("rt_pair_make");
                    } else {
                        code.mov_rr(RAX, RDX);
                    }
                    code.push(RAX);
                    code.pop(R11);
                    code.pop(R10);
                    code.push(R11);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R10);
                    code.call("rt_pair_make");
                    let slot = self.var_slots[var];
                    code.store(slot, RAX);
                    code.pop(RAX);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 remove() စာရင်း လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    code.label(&index_skip);
                    return Ok(());
                }
                let remove_skip = format!("remove_index_skip_{}", self.next_site());
                self.load(code, data, base);
                code.mov_rr(R11, RAX);
                self.load_int_index(code, data, index, line, Some(&remove_skip))?;
                code.mov_rr(RCX, RAX);
                code.mov_rr(RAX, R11);
                code.call("rt_remove_seq");
                let slot = self.var_slots[var];
                code.store(slot, RAX);
                if dest_kind == Some(Kind::Dynamic) {
                    // The removed element's tag arrives in `rcx`, so the answer
                    // keeps it, exactly as `pop` does.
                    code.mov_rr(RAX, RDX);
                    code.mov_rr(RDI, RCX);
                    code.call("rt_pair_make");
                } else {
                    code.mov_rr(RAX, RDX);
                }
                code.label(&remove_skip);
            }
            // `sort`: a stable insertion sort in the runtime, over a copy.
            // The selector tells it which comparison to use: an int, a float
            // or a string comparison (`rt_cmp_str`).
            Builtin::Sort => {
                let base = args
                    .first()
                    .ok_or_else(|| unsupported("`sort` with no argument"))?;
                // The first argument is not a variable: the call raises the
                // value model's `E110` with the call line at run time, and a
                // clause for `E110` catches it.
                let Operand::Var(var) = base else {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        crate::shared::errors::PUSH_NEEDS_LIST_VARIABLE,
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                };
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if self.kind(base)? == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::list_needed_detail("class object"),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag. Only a list can be sorted; other tags raise
                // `E110`.
                if self.kind(base)? == Kind::Dynamic {
                    let site = self.next_site();
                    let list_label = format!("sort_dyn_list_{site}");
                    let fail = format!("sort_dyn_fail_{site}");
                    let done = format!("sort_dyn_done_{site}");
                    self.load(code, data, base);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &list_label);
                    code.jmp(&fail);
                    code.label(&list_label);
                    code.mov_rr(RAX, R11);
                    code.mov_imm32_zero(RDI, line as u32);
                    code.call("rt_dyn_sort");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    let slot = self.var_slots[var];
                    code.store(slot, RAX);
                    code.jmp(&done);
                    code.label(&fail);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 sort() စာရင်း လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                // A homogeneous list of ints, floats or strings uses the fast
                // runtime sort. Every other element shape -- a heterogeneous
                // list, an empty list with no settled element shape, or a kind
                // with no order -- is sorted by the tag-aware runtime sort; a
                // pair with no order raises the value model's `E110` with the
                // call's line.
                let selector = match self.elem_kind(base) {
                    Some(Kind::Int) => Some(0),
                    Some(Kind::Float) => Some(1),
                    Some(Kind::Str) => Some(2),
                    _ => None,
                };
                self.load(code, data, base);
                if let Some(selector) = selector {
                    code.mov_imm32(RDI, selector);
                    code.call("rt_sort_seq");
                } else {
                    code.mov_imm32_zero(RDI, line as u32);
                    code.call("rt_dyn_sort");
                }
                let slot = self.var_slots[var];
                code.store(slot, RAX);
            }
            // `reverse` answers a fresh descriptor with the elements in the
            // opposite order, through the runtime's `rt_reverse_seq`. A list
            // held in a variable is reversed in place (the binding takes the
            // fresh descriptor), while a tuple or any other expression is
            // reversed as a value and its binding is left alone -- which is
            // exactly what the interpreter's `call_reverse` does.
            Builtin::Reverse => {
                let arg = args
                    .first()
                    .ok_or_else(|| unsupported("`reverse` with no argument"))?;
                let kind = self.kind(arg)?;
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                if kind == Kind::Object {
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        "စာရင်း သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ class object ရပါသည်",
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                // A value whose tag is only known at run time: dispatch on it.
                // A list reverses in place when held in a variable, a tuple and
                // a text are reversed as copies, and every answer carries its
                // own tag in a pair.
                if kind == Kind::Dynamic {
                    let site = self.next_site();
                    let list = format!("reverse_dyn_list_{site}");
                    let tuple = format!("reverse_dyn_tuple_{site}");
                    let text = format!("reverse_dyn_text_{site}");
                    let bad = format!("reverse_dyn_bad_{site}");
                    let done = format!("reverse_dyn_done_{site}");
                    self.load(code, data, arg);
                    code.mov_rr(R10, RAX);
                    code.load_ptr_disp32(R9, R10, 0);
                    code.load_ptr_disp32(R11, R10, 8);
                    code.cmp_imm32(R9, TAG_LIST as i32);
                    code.jcc(CC_E, &list);
                    code.cmp_imm32(R9, TAG_TUPLE as i32);
                    code.jcc(CC_E, &tuple);
                    code.cmp_imm32(R9, TAG_STR as i32);
                    code.jcc(CC_E, &text);
                    code.jmp(&bad);
                    code.label(&list);
                    code.mov_rr(RAX, R11);
                    code.call("rt_reverse_seq");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_LIST as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    if let Operand::Var(var) = arg {
                        let slot = self.var_slots[var];
                        code.store(slot, RAX);
                    }
                    code.jmp(&done);
                    code.label(&tuple);
                    code.mov_rr(RAX, R11);
                    code.call("rt_reverse_seq");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_TUPLE as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&text);
                    code.mov_rr(RAX, R11);
                    code.call("rt_clusters_list");
                    code.call("rt_reverse_seq");
                    let empty = data.intern("");
                    code.mov_rr(R11, RAX);
                    code.mov_data_address(RDX, empty);
                    code.mov_rr(RAX, R11);
                    code.call("rt_join_seq");
                    code.mov_rr(R11, RAX);
                    code.mov_imm32(RDI, TAG_STR as i32);
                    code.mov_rr(RAX, R11);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&bad);
                    self.raise_e110_kind(
                        code,
                        data,
                        "E110 reverse() စာရင်း သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ ",
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                self.load(code, data, arg);
                if kind == Kind::Str {
                    code.call("rt_clusters_list");
                }
                code.call("rt_reverse_seq");
                if kind == Kind::Str {
                    let empty = data.intern("");
                    code.mov_rr(R11, RAX);
                    code.mov_data_address(RDX, empty);
                    code.mov_rr(RAX, R11);
                    code.call("rt_join_seq");
                }
                if kind == Kind::List {
                    if let Operand::Var(var) = arg {
                        let slot = self.var_slots[var];
                        code.store(slot, RAX);
                    }
                }
            }
            Builtin::Min | Builtin::Max => {
                let keep = match builtin {
                    Builtin::Min => false,
                    _ => true,
                };
                args.first()
                    .ok_or_else(|| unsupported(&format!("`{}` with no argument", name)))?;
                let kinds = args
                    .iter()
                    .map(|arg| self.kind(arg))
                    .collect::<Result<Vec<Kind>, String>>()?;
                // A `null` candidate is the value model's no-line `E110` at
                // run time (N1-1). Every argument is still evaluated left to
                // right, as an eagerly evaluated call does.
                if kinds.contains(&Kind::Null) {
                    for arg in args {
                        self.load(code, data, arg);
                    }
                    self.raise_e110_null(code, data, name);
                    return Ok(());
                }
                // A settled non-number candidate raises the value model's
                // `E110` with the call's line at run time, catchable by a
                // clause. Every argument is still evaluated left to right.
                if let Some(bad) = kinds
                    .iter()
                    .copied()
                    .find(|kind| !kind.is_number() && *kind != Kind::Dynamic)
                {
                    for arg in args {
                        self.load(code, data, arg);
                    }
                    let message = crate::shared::errors::builtin_error(
                        Some(line),
                        name,
                        &crate::shared::errors::number_needed_detail(bad.mm_name()),
                    );
                    self.raise_static(code, data, "E110", &message);
                    return Ok(());
                }
                let kind = kinds[0];
                let mixed = kinds.iter().skip(1).any(|other| *other != kind)
                    || kinds.iter().any(|other| *other == Kind::Dynamic);
                if mixed {
                    // An int, a float or a dynamic candidate: the candidates
                    // are compared as doubles, but the answer is the winning
                    // argument itself, so its original tag and word are what
                    // the program sees. A dynamic candidate whose tag is not a
                    // number raises the value model's `E110` at run time.
                    let site = self.next_site();
                    let area = (((args.len() as u32) * 16 + 15) / 16) * 16;
                    let done = format!("minmax_dyn_done_{site}");
                    let fail = format!("minmax_dyn_fail_{site}");
                    code.sub_rsp(area);
                    for (position, arg) in args.iter().enumerate() {
                        let arg_kind = self.kind(arg)?;
                        if arg_kind == Kind::Dynamic {
                            self.load(code, data, arg);
                            code.mov_rr(R11, RAX);
                            code.load_ptr_disp32(R9, R11, 0);
                            let tag_ok = format!("minmax_dyn_tag_ok_{site}_{position}");
                            code.cmp_imm32(R9, TAG_INT as i32);
                            code.jcc(CC_E, &tag_ok);
                            code.cmp_imm32(R9, TAG_FLOAT as i32);
                            code.jcc(CC_E, &tag_ok);
                            code.jmp(&fail);
                            code.label(&tag_ok);
                            code.load_ptr_disp32(R10, R11, 8);
                            code.mov_rr(RAX, R9);
                            code.store_rsp32((position * 16) as i32, RAX);
                            code.store_rsp32((position * 16 + 8) as i32, R10);
                        } else {
                            if !arg_kind.is_number() {
                                return Err(unsupported(&format!(
                                    "`{}` over {} values",
                                    name,
                                    arg_kind.name()
                                )));
                            }
                            self.load(code, data, arg);
                            let tag = arg_kind.tag() as i32;
                            code.mov_rr(RCX, RAX);
                            code.mov_imm32(RAX, tag);
                            code.store_rsp32((position * 16) as i32, RAX);
                            code.store_rsp32((position * 16 + 8) as i32, RCX);
                        }
                    }
                    for position in 1..args.len() {
                        let replace = format!("minmax_dyn_replace_{site}_{position}");
                        let skip = format!("minmax_dyn_skip_{site}_{position}");
                        let best_float = format!("minmax_dyn_best_float_{site}_{position}");
                        let best_ok = format!("minmax_dyn_best_ok_{site}_{position}");
                        let cand_float = format!("minmax_dyn_cand_float_{site}_{position}");
                        let cand_ok = format!("minmax_dyn_cand_ok_{site}_{position}");
                        code.load_rsp(RAX, 0);
                        code.load_rsp(RCX, 8);
                        code.load_rsp32(R9, (position * 16) as i32);
                        code.load_rsp32(R10, (position * 16 + 8) as i32);
                        code.cmp_imm32(RAX, TAG_FLOAT as i32);
                        code.jcc(CC_E, &best_float);
                        code.cvtsi2sd(XMM0, RCX);
                        code.jmp(&best_ok);
                        code.label(&best_float);
                        code.movq_xmm_gpr(XMM0, RCX);
                        code.label(&best_ok);
                        code.cmp_imm32(R9, TAG_FLOAT as i32);
                        code.jcc(CC_E, &cand_float);
                        code.cvtsi2sd(XMM1, R10);
                        code.jmp(&cand_ok);
                        code.label(&cand_float);
                        code.movq_xmm_gpr(XMM1, R10);
                        code.label(&cand_ok);
                        code.ucomisd(XMM0, XMM1);
                        // A NaN compares Equal in the value model, so the
                        // earlier candidate stays; unordered never wins.
                        code.jcc(CC_P, &skip);
                        if keep {
                            // `max`: replace when the kept value is below.
                            code.jcc(CC_B, &replace);
                        } else {
                            // `min`: replace when the kept value is above.
                            code.jcc(CC_A, &replace);
                        }
                        code.jmp(&skip);
                        code.label(&replace);
                        code.store_rsp(0, R9);
                        code.store_rsp(8, R10);
                        code.label(&skip);
                    }
                    code.load_rsp(RAX, 0);
                    code.load_rsp(RCX, 8);
                    code.add_rsp(area);
                    code.mov_rr(RDI, RAX);
                    code.mov_rr(RAX, RCX);
                    code.call("rt_pair_make");
                    code.jmp(&done);
                    code.label(&fail);
                    code.add_rsp(area);
                    self.raise_e110_kind(
                        code,
                        data,
                        &format!("E110 {}() ကိန်း လိုအပ်ပါသည်၊ ", name),
                        " ရပါသည်",
                    );
                    code.mov_imm32_zero(RAX, 0);
                    code.label(&done);
                    return Ok(());
                }
                let area = (((args.len() as u32) * 8 + 15) / 16) * 16;
                code.sub_rsp(area);
                for (position, arg) in args.iter().enumerate() {
                    self.load(code, data, arg);
                    code.store_rsp32((position * 8) as i32, RAX);
                }
                code.load_rsp(RAX, 0);
                let site = self.next_site();
                for position in 1..args.len() {
                    let replace = format!("minmax_{site}_{position}");
                    let skip = format!("minmax_skip_{site}_{position}");
                    code.load_rsp32(RCX, (position * 8) as i32);
                    if kind == Kind::Float {
                        code.movq_xmm_gpr(XMM0, RAX);
                        code.movq_xmm_gpr(XMM1, RCX);
                        code.ucomisd(XMM0, XMM1);
                        if keep {
                            // `max`: replace when the kept value is below the
                            // candidate. Unordered (NaN) must not replace.
                            code.jcc(CC_P, &skip);
                            code.jcc(CC_B, &replace);
                        } else {
                            // `min`: replace when it is above the candidate;
                            // unordered is neither above nor below.
                            code.jcc(CC_A, &replace);
                        }
                    } else {
                        code.cmp_rr(RAX, RCX);
                        code.jcc(if keep { CC_L } else { CC_G }, &replace);
                    }
                    code.jmp(&skip);
                    code.label(&replace);
                    code.mov_rr(RAX, RCX);
                    code.label(&skip);
                }
                code.add_rsp(area);
            }
        }
        Ok(())
    }

    /// Emit `floor`, `ceil` or `round`, leaving the int in `rax`.
    ///
    /// The interpreter converts the argument to a double, rounds it, and casts
    /// with `as i64`, which saturates: a NaN is 0, anything at or past `2^63`
    /// is `i64::MAX` and anything below `-2^63` is `i64::MIN`. Converting an
    /// int to a double first (rather than rounding the int directly) is what
    /// keeps a value beyond 2^53 on the interpreter's side of the rounding.
    ///
    /// Truncation is `cvttsd2si`, exact because the out-of-range values were
    /// branched away; the difference between the value and its truncation is
    /// then compared against zero (for floor/ceil) or half away from zero
    /// (for the interpreter's `f64::round`).
    fn round_call(
        &mut self,
        code: &mut Code,
        data: &mut Data,
        arg: &Operand,
        mode: Builtin,
    ) -> Result<(), String> {
        match self.kind(arg)? {
            Kind::Int => {
                self.load(code, data, arg);
                code.cvtsi2sd(XMM0, RAX);
            }
            Kind::Float => {
                self.load(code, data, arg);
                code.movq_xmm_gpr(XMM0, RAX);
            }
            // `analyze` refuses a non-numeric argument before this runs.
            other => return Err(unsupported(&format!("rounding a {} value", other.name()))),
        }
        self.round_xmm0(code, mode);
        Ok(())
    }

    /// Round `xmm0` to a whole number in `rax` (`floor`, `ceil` or half away
    /// from zero), the interpreter's numeric builtins.
    fn round_xmm0(&mut self, code: &mut Code, mode: Builtin) {
        let site = self.next_site();
        let nan = format!("rnd_nan_{site}");
        let family = format!("rnd_family_{site}");
        let big = format!("rnd_big_{site}");
        let small = format!("rnd_small_{site}");
        let inc = format!("rnd_inc_{site}");
        let dec = format!("rnd_dec_{site}");
        let done = format!("rnd_done_{site}");

        // NaN is the only unordered pair against itself; it casts to 0.
        code.ucomisd(XMM0, XMM0);
        code.jcc(CC_P, &nan);
        // At or past 2^63 saturates to the maximum.
        code.mov_imm64(RCX, 0x43E0_0000_0000_0000);
        code.movq_xmm_gpr(XMM1, RCX);
        code.ucomisd(XMM0, XMM1);
        code.jcc(CC_B, &family);
        code.jmp(&big);
        code.label(&family);
        // Below -2^63 saturates to the minimum (exactly -2^63 converts).
        code.mov_imm64(RCX, 0xC3E0_0000_0000_0000);
        code.movq_xmm_gpr(XMM1, RCX);
        code.ucomisd(XMM0, XMM1);
        code.jcc(CC_B, &small);

        code.cvttsd2si(RAX, XMM0);
        // fraction = value - truncation, in `xmm0`, compared with 0.
        code.cvtsi2sd(XMM1, RAX);
        code.subsd(XMM0, XMM1);
        code.xorpd(XMM2, XMM2);
        match mode {
            Builtin::Floor => {
                // A negative fraction means the truncation went up.
                code.ucomisd(XMM0, XMM2);
                code.jcc(CC_B, &dec);
            }
            Builtin::Ceil => {
                code.ucomisd(XMM0, XMM2);
                code.jcc(CC_A, &inc);
            }
            _ => {
                // `f64::round` is half away from zero: 0.5 and above rounds
                // up, -0.5 and below rounds down.
                code.mov_imm64(RCX, 0x3FE0_0000_0000_0000);
                code.movq_xmm_gpr(XMM1, RCX);
                code.ucomisd(XMM0, XMM1);
                code.jcc(CC_AE, &inc);
                code.mov_imm64(RCX, 0xBFE0_0000_0000_0000);
                code.movq_xmm_gpr(XMM1, RCX);
                code.ucomisd(XMM0, XMM1);
                code.jcc(CC_BE, &dec);
            }
        }
        code.jmp(&done);
        code.label(&inc);
        code.inc(RAX);
        code.jmp(&done);
        code.label(&dec);
        code.dec(RAX);
        code.jmp(&done);
        code.label(&nan);
        code.mov_imm32_zero(RAX, 0);
        code.jmp(&done);
        code.label(&big);
        code.mov_imm64(RAX, i64::MAX as u64);
        code.jmp(&done);
        code.label(&small);
        code.mov_imm64(RAX, i64::MIN as u64);
        code.label(&done);
    }

    /// Equality between two floats, with the bits of both in `rax` and `rcx`.
    /// The interpreter compares the printed forms, so `0.0` and `-0.0` differ
    /// (their bits differ too) while `NaN` equals `NaN` (both print `NaN`,
    /// although their bits need not match). Leaves 0 or 1 in `rax`.
    fn float_equality(&mut self, code: &mut Code, op: &str) {
        let site = self.next_site();
        let equal = format!("feq_eq_{site}");
        let different = format!("feq_ne_{site}");
        let done = format!("feq_done_{site}");
        code.cmp_rr(RAX, RCX);
        code.jcc(CC_E, &equal);
        // Not the same bits: equal only if both are NaN.
        code.mov_imm64(R11, 0x7fff_ffff_ffff_ffff);
        code.mov_rr(R10, RAX);
        code.and_rr(R10, R11);
        code.mov_imm64(R11, 0x7ff0_0000_0000_0000);
        code.cmp_rr(R10, R11);
        code.jcc(CC_LE, &different);
        code.mov_rr(R10, RCX);
        code.mov_imm64(R11, 0x7fff_ffff_ffff_ffff);
        code.and_rr(R10, R11);
        code.mov_imm64(R11, 0x7ff0_0000_0000_0000);
        code.cmp_rr(R10, R11);
        code.jcc(CC_G, &equal);
        code.jmp(&different);
        code.label(&equal);
        code.mov_imm32_zero(RAX, 1);
        code.jmp(&done);
        code.label(&different);
        code.mov_imm32_zero(RAX, 0);
        code.label(&done);
        if op == "!=" {
            code.mov_imm32(RCX, 1);
            code.xor_rr(RAX, RCX);
        }
    }

    /// `%` as the interpreter's `rem_euclid`: a non-negative remainder. The
    /// divisor is in `rcx` and the dividend in `rax` on entry; the result is
    /// left in `rax`.
    fn remainder(&mut self, code: &mut Code, guard: bool) {
        let site = self.site;
        self.site += 1;
        let add = format!("rem_a_{}", site);
        let done = format!("rem_d_{}", site);
        let nonzero = format!("rem_n_{}", site);

        if guard {
            // A zero divisor panics. It has to be a `call`, not a jump, or the
            // panic routine would run with the stack 8 bytes off its aligned
            // position.
            code.test_rr(RCX, RCX);
            code.jcc(CC_NE, &nonzero);
            code.call("rt_panic_zero");
            code.ud2();
            code.label(&nonzero);
        }
        code.cqo();
        code.idiv(RCX);
        // rdx = a % b; make it non-negative the way `rem_euclid` does.
        code.test_rr(RDX, RDX);
        code.jcc(CC_NS, &done);
        code.mov_rr(R10, RCX);
        code.test_rr(R10, R10);
        code.jcc(CC_NS, &add);
        code.neg(R10);
        code.label(&add);
        code.add_rr(RDX, R10);
        code.label(&done);
        code.mov_rr(RAX, RDX);
    }
}
