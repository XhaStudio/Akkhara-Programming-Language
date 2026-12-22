//! Instruction selection: MIR to x86-64 target instructions.
//!
//! This module decides what instructions each function needs, in what order,
//! and which runtime routines join them. It records [`Inst`] values through
//! [`Code`]; `encode` turns that stream into machine bytes afterwards.

use super::analyze;
use super::gen::{block_label, function_label, slots, Data, Gen, Image, ARENA_SIZE};
use super::inst::*;
use super::regalloc::RegAlloc;
use super::Kind;
use crate::ir::mir::*;
use crate::runtime::{self, Target};
use crate::scope::symbol::VarId;

/// Compile a whole MIR program into one image.
pub(crate) fn compile(program: &MirProgram, target: Target) -> Result<Image, String> {
    let typed = analyze(program)?;
    // The `App` library opens a window: `user32` on Windows, and an X11
    // window over the local socket on Linux (N4-1: `App.*` calls outside the
    // window spike are refused in `app_call`).
    let uses_app = crate::backend::app::uses(program);
    let uses_request = crate::backend::request_url::uses(program);
    // A literal path is checked here, with the interpreter's own rules and
    // sentences, before a byte is emitted; a path computed at run time is
    // checked when the registration runs (`rt_route_add`). The handler names
    // are what `native_dispatch` binds the table's handler against.
    crate::backend::routes::collect(program)?;
    let handlers = crate::backend::routes::handlers(program);
    // The callbacks a compiled `App` program may invoke by control id, and one
    // `.data` slot per function for their capture descriptors (N2).
    let app_callbacks = if uses_app {
        crate::backend::app::callbacks(program, &typed)?
    } else {
        Vec::new()
    };

    let alloc = RegAlloc::new();
    let mut code = Code::new();
    let mut data = Data::default();
    // A raise in flight: the text before its message, its identity and the
    // message itself. A zero prefix means "no raise pending".
    let error_prefix = data.reserve_slot();
    let error_identity = data.reserve_slot();
    let error_payload = data.reserve_slot();
    // Non-zero while `rt_str_float` runs: the float formatter then builds the
    // string instead of writing it to stdout.
    let str_mode = data.reserve_slot();
    // A pointer per function to the capture descriptor `App.run` builds for a
    // callback that closes over top-level bindings (N2); zero for the rest.
    let app_capture_slots = if uses_app {
        data.reserve_slots(program.functions.len())
    } else {
        0
    };
    // The heap: the zeroed first chunk in the image, its bump state, the next
    // chunk's size and one free-list head per size class.
    let arena = data.reserve_arena(ARENA_SIZE as usize);
    let heap = runtime::heap::Heap {
        cur: data.reserve_slot(),
        end: data.reserve_slot(),
        chunk: data.blob(&(ARENA_SIZE as u64).to_le_bytes()),
        lists: data.reserve_slots(runtime::heap::FREE_LISTS),
        arena,
        arena_size: ARENA_SIZE,
    };
    // The route table is filled while the program runs: one word of count, then
    // five words per route (`rt_route_add`). A program with no registration
    // reserves only the count. `Allow` needs a slot per route, one for `HEAD`,
    // and the count.
    let route_table = data.reserve_slots(if handlers.is_empty() {
        1
    } else {
        1 + 5 * crate::backend::routes::MAX_ROUTES
    });
    let serving = program_serves(program);
    let allow = data.reserve_slots(if handlers.is_empty() {
        2
    } else {
        crate::backend::routes::MAX_ROUTES + 2
    });
    let mut imports = Vec::new();
    // Label names must be unique across the whole image: `finish` resolves a
    // branch to the first label that matches, so a per-function counter would
    // let a jump in one function land in another.
    let mut site = 0u32;
    // The bindings each routine closes over, so `Operand::Fn` can copy them
    // into a fresh descriptor where the value is created.
    let libraries = program.libraries.clone();
    let fn_captures: Vec<Vec<VarId>> = program
        .functions
        .iter()
        .map(|function| function.captures.clone())
        .collect();

    for (index, function) in program.functions.iter().enumerate() {
        let typed_fn = &typed.functions[index];
        let slots = slots(function);
        let mut gen = Gen {
            kinds: typed_fn.temps.clone(),
            var_kinds: typed_fn.vars.clone(),
            elems: typed_fn.elems.clone(),
            var_elems: typed_fn.var_elems.clone(),
            fn_shapes: typed_fn.fn_shapes.clone(),
            var_fn_shapes: typed_fn.var_fn_shapes.clone(),
            names: typed.names.clone(),
            fn_labels: typed_fn.fn_labels.clone(),
            var_fn_labels: typed_fn.var_fn_labels.clone(),
            fn_captures: fn_captures.clone(),
            libraries: libraries.clone(),
            slots: slots.temps,
            var_slots: slots.vars,
            callees: typed.clone_indexes(),
            app_callbacks: app_callbacks.clone(),
            app_capture_slots,
            site,
            function: index,
            target,
            error_prefix,
            error_identity,
            error_payload,
        };

        code.label(&function_label(index));
        code.push(RBP);
        code.mov_rbp_rsp();
        code.sub_rsp(slots.frame);
        // On Windows the console must be set to UTF-8 before the first write,
        // or Myanmar (and any non-ASCII) text prints as the old codepage's
        // mojibake. `rt_console_init` is emitted only for a Windows target.
        if index == 0 && target == Target::WindowsX86_64 {
            code.call("rt_console_init");
        }
        // The parameters arrive in registers and live in frame slots from the
        // first instruction on.
        for (position, param) in function.params.iter().enumerate() {
            if let Some(slot) = gen.var_slots.get(param) {
                code.store(*slot, alloc.argument(position));
            }
        }
        // A capturing routine reads the values it closed over from the
        // descriptor the caller left in `r11`, into its own frame slots. The
        // copy is by value, so a write inside the body stays local to the call.
        if !function.captures.is_empty() {
            for (position, var) in function.captures.iter().enumerate() {
                if let Some(slot) = gen.var_slots.get(var) {
                    code.load_ptr_disp32(RAX, R11, 8 + 8 * position as i32);
                    code.store(*slot, RAX);
                }
            }
        }

        for block in &function.blocks {
            code.label(&block_label(index, block.id));
            for instruction in &block.insts {
                gen.instruction(&mut code, &mut data, instruction)?;
            }
            match &block.term {
                Some(Terminator::Goto(next)) => code.jmp(&block_label(index, *next)),
                Some(Terminator::Branch {
                    cond,
                    then_block,
                    else_block,
                    line,
                    target,
                }) => {
                    gen.load(&mut code, &mut data, cond);
                    if gen.kind(cond)? == Kind::Null {
                        // A `null` is the value model's `E043` at run time, at
                        // the condition's own line; the raise leaves through
                        // the same handler a call's error check uses (step 8H).
                        let message = format!(
                            "E043 လိုင်း {} တွင် null တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။",
                            line
                        );
                        gen.raise_static(&mut code, &mut data, "E043", &message);
                        code.jmp(&block_label(index, *target));
                    }
                    code.test_rr(RAX, RAX);
                    code.jcc(CC_NE, &block_label(index, *then_block));
                    code.jmp(&block_label(index, *else_block));
                }
                Some(Terminator::Return(Some(value))) => {
                    gen.load(&mut code, &mut data, value);
                    code.leave();
                    code.ret();
                }
                Some(Terminator::Return(None)) => {
                    code.mov_imm32_zero(alloc.result(), 0);
                    code.leave();
                    code.ret();
                }
                Some(Terminator::Exit) => {
                    code.mov_imm32_zero(RAX, 0);
                    code.call("rt_exit");
                }
                // An uncaught raise: the runtime prints the interpreter's
                // `E178` line and exits 1.
                Some(Terminator::ReportError) => {
                    code.call("rt_report_error");
                    code.ud2();
                }
                // Leave with the raise pending; the caller's check picks it up.
                Some(Terminator::Propagate) => {
                    code.mov_imm32_zero(alloc.result(), 0);
                    code.leave();
                    code.ret();
                }
                None => {}
            }
        }
        site = gen.site;
    }

    runtime::emit(
        &mut code,
        &mut data,
        target,
        &mut imports,
        error_prefix,
        error_identity,
        error_payload,
        str_mode,
        heap,
        uses_app,
        uses_request,
    );
    if !handlers.is_empty() {
        crate::runtime::route_add::emit(&mut code, &mut data, route_table);
    }
    if serving {
        crate::runtime::emit_serve(
            &mut code,
            &mut data,
            crate::runtime::raise::ErrorSlots {
                prefix: error_prefix,
                identity: error_identity,
                payload: error_payload,
            },
            route_table,
            allow,
        );
        super::dispatch::emit(
            &mut code,
            &mut data,
            program,
            &typed,
            &handlers,
            route_table,
            error_identity,
        )?;
    }
    // The button callbacks, bound by name: `native_app_click` is what the
    // window procedure calls when the system reports a click.
    if uses_app {
        crate::backend::app::emit_click(
            &mut code,
            program,
            &typed,
            error_identity,
            app_capture_slots,
        )?;
    }
    let code = alloc.run(code);
    let (text, data_fixups) = code.finish()?;
    Ok(Image {
        entry: 0,
        text,
        data: data.bytes,
        data_fixups,
        data_pointers: data.pointers,
        imports,
    })
}

/// Whether the program calls `serve` anywhere, which is what decides whether
/// the loop is emitted at all.
fn program_serves(program: &MirProgram) -> bool {
    program
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.insts)
        .any(|instruction| {
            let MirInst::LibCall { lib, func, .. } = instruction else {
                return false;
            };
            crate::stdlib::resolve_library(lib, &program.libraries)
                .and_then(|canonical| crate::stdlib::native_library_function(canonical, func))
                .is_some_and(|(name, _)| name == "serve")
        })
}

