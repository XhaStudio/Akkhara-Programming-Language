//! The `App` library's build-time half: the button callbacks, bound by name.
//!
//! A click handler is the *name* of an Akkhara function, written as text
//! where the button is made (`App.button(w, "Save", 20, 60, "on_save")`). The
//! interpreter resolves that name when the click arrives; a compiled program
//! resolves it here, once, and emits `native_app_click`, which
//! `runtime::app`'s window procedure calls with the control's id. Each
//! callback gets one id, `100 + its index`, so two buttons with the same
//! callback share an id and both call the same function, and a button with
//! no callback takes `0`, which no branch answers.
//!
//! `native_app_click(id)` answers `rax` the word and `rdx` the tag, or
//! `rdx = 0xFFFF` when the callback left a run-time failure pending -- the
//! window then stops, and `App.run`'s generated check reports it, exactly
//! the way the interpreter's `App.run` hands a raising callback back.

use std::collections::BTreeSet;

use super::x86_64::encode::*;
use super::x86_64::{function_label, Code, TypedProgram};
use crate::ir::mir::{Const, MirInst, MirProgram, Operand};
use crate::runtime::serve::TAG_RAISED;

/// The id of the first button callback: `100 + the callback's index`.
pub(crate) const FIRST_BUTTON_ID: i32 = 100;

/// Whether the program calls the `App` library at all, which is what decides
/// whether the window runtime and `native_app_click` are emitted.
pub(crate) fn uses(program: &MirProgram) -> bool {
    program
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.insts)
        .any(|instruction| {
            let MirInst::LibCall { lib, .. } = instruction else {
                return false;
            };
            crate::stdlib::resolve_library(lib, &program.libraries) == Some("app")
        })
}

/// The functions a compiled callback calls, by index: each button's,
/// `on_key`'s and `every`'s callback name (step 8K-6 adds the last two),
/// resolved the way the interpreter resolves it when the event arrives.
/// Sorted, so the emitted chain does not depend on the order the library
/// calls happen to have.
pub(crate) fn callbacks(program: &MirProgram, typed: &TypedProgram) -> Result<Vec<usize>, String> {
    let mut indexes = BTreeSet::new();
    for instruction in program
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.insts)
    {
        let MirInst::LibCall {
            lib, func, args, ..
        } = instruction
        else {
            continue;
        };
        let Some(canonical) = crate::stdlib::resolve_library(lib, &program.libraries) else {
            continue;
        };
        let Some((name, _)) = crate::stdlib::native_library_function(canonical, func) else {
            continue;
        };
        let callback = match name {
            "button" => args.get(4),
            "on_key" | "every" => args.get(2),
            _ => continue,
        };
        let Some(Operand::Const(Const::Str(callback))) = callback else {
            continue;
        };
        let Some(index) = typed.index_of(callback) else {
            return Err(super::x86_64::unsupported(&format!(
                "a {name} whose callback \"{callback}\" is not a function of this program"
            )));
        };
        indexes.insert(index);
    }
    Ok(indexes.into_iter().collect())
}

/// Emit `native_app_click`: the control id in `rdi`, answered by the
/// callback that owns it.
pub(crate) fn emit_click(
    code: &mut Code,
    program: &MirProgram,
    typed: &TypedProgram,
    identity: u32,
    capture_slots: u32,
) -> Result<(), String> {
    let callbacks = callbacks(program, typed)?;
    code.label("native_app_click");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    for index in callbacks {
        let next = format!("app_click_next_{index}");
        code.cmp_imm32(RDI, FIRST_BUTTON_ID + index as i32);
        code.jcc(CC_NE, &next);
        // A capturing callback reads its top-level captures from the
        // descriptor `App.run` stored in this slot (N2); `r11` carries it for
        // the prologue, exactly like a direct call's capture descriptor.
        if !program.functions[index].captures.is_empty() {
            code.mov_data_address(RCX, capture_slots + 8 * index as u32);
            code.load_ptr(R11, RCX);
        }
        code.call(&function_label(index));
        // A callback that raised leaves its error pending: the window stops
        // and `run` hands the failure back.
        code.mov_data_address(RCX, identity);
        code.load_ptr(RDX, RCX);
        code.test_rr(RDX, RDX);
        code.jcc(CC_NE, "app_click_raised");
        code.xor_rr(RAX, RAX);
        code.xor_rr(RDX, RDX);
        code.leave();
        code.ret();
        code.label(&next);
    }
    // A control no callback owns: nothing, like a button with no callback.
    code.xor_rr(RAX, RAX);
    code.xor_rr(RDX, RDX);
    code.leave();
    code.ret();
    code.label("app_click_raised");
    code.xor_rr(RAX, RAX);
    code.mov_imm32(RDX, TAG_RAISED as i32);
    code.leave();
    code.ret();
    Ok(())
}
