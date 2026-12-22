//! A 64-bit Mach-O executable for macOS x86-64, written byte by byte.
//!
//! The file is a complete `MH_EXECUTE` image: a `__PAGEZERO` segment catches
//! null, a `__TEXT` segment maps the header, load commands and code (R|X), a
//! `__DATA` segment maps the constants and writable data (R|W), and `LC_MAIN`
//! names the entry point. `LC_LOAD_DYLINKER` names `/usr/lib/dyld` and
//! `LC_VERSION_MIN_MACOSX` asks for macOS 10.14. The program uses no
//! libraries; it reaches the system with Darwin syscalls, so no symbols or
//! imports are needed.
//!
//! Layout: `[mach_header_64 32][load commands 528][__text][pad to page]
//! [__data]`. The whole first segment starts at [`BASE`] (`0x100000000`), the
//! usual macOS executable base, so absolute addresses baked into the code need
//! no relocations.

use super::ObjectWriter;
use crate::backend::x86_64::Image;

/// Where the image is mapped. Fixed, so absolute addresses baked into the code
/// stay valid without relocations.
pub(crate) const BASE: u64 = 0x1_0000_0000;

const PAGE: usize = 0x1000;
const HEADER_AND_COMMANDS: usize = 32 + 528;

const LC_SEGMENT_64: u32 = 0x19;
const LC_LOAD_DYLINKER: u32 = 0x0e;
const LC_VERSION_MIN_MACOSX: u32 = 0x24;
const LC_MAIN: u32 = 0x8000_0028;

const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_SUBTYPE_X86_64_ALL: u32 = 3;
const MH_EXECUTE: u32 = 2;
const MH_FLAGS: u32 = 0x1 | 0x4 | 0x80; // MH_NOUNDEFS | MH_DYLDLINK | MH_TWOLEVEL

/// The Mach-O writer.
pub(crate) struct Macho;

impl ObjectWriter for Macho {
    fn write(&self, image: &mut Image) -> Result<Vec<u8>, String> {
        Ok(build(image))
    }
}

fn page_align(value: usize) -> usize {
    (value + PAGE - 1) & !(PAGE - 1)
}

fn build(image: &mut Image) -> Vec<u8> {
    let text_start = HEADER_AND_COMMANDS;
    let data_start = page_align(text_start + image.text.len());
    image.patch(BASE + data_start as u64);
    let data_len = image.data.len();
    let data_vmsize = if data_len == 0 { PAGE } else { page_align(data_len) };
    let text_vmsize = data_start;
    let total = data_start + data_len;

    let mut file = Vec::with_capacity(total);
    // mach_header_64 (32 bytes).
    file.extend_from_slice(&0xFEED_FACFu32.to_le_bytes()); // magic
    file.extend_from_slice(&CPU_TYPE_X86_64.to_le_bytes());
    file.extend_from_slice(&CPU_SUBTYPE_X86_64_ALL.to_le_bytes());
    file.extend_from_slice(&MH_EXECUTE.to_le_bytes());
    file.extend_from_slice(&6u32.to_le_bytes()); // ncmds
    file.extend_from_slice(&528u32.to_le_bytes()); // sizeofcmds
    file.extend_from_slice(&MH_FLAGS.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes()); // reserved

    // __PAGEZERO: the first 4 GiB, no access, so a null read faults.
    segment_command(&mut file, "__PAGEZERO", 0, 0x1_0000_0000, 0, 0, 0, 0, &[]);

    // __TEXT: header, load commands and code.
    segment_command(
        &mut file,
        "__TEXT",
        BASE,
        text_vmsize as u64,
        0,
        text_vmsize as u64,
        7,
        5,
        &[
            Section {
                name: b"__text",
                addr: BASE + text_start as u64,
                size: image.text.len() as u64,
                offset: text_start as u32,
                align: 4,
                flags: 0x8000_0400, // S_ATTR_PURE_INSTRUCTIONS | S_ATTR_SOME_INSTRUCTIONS
            },
            Section {
                name: b"__data",
                addr: BASE + data_start as u64,
                size: data_len as u64,
                offset: data_start as u32,
                align: 3,
                flags: 0,
            },
        ],
    );

    // __DATA: the image's data at its own page-aligned address.
    segment_command(
        &mut file,
        "__DATA",
        BASE + data_start as u64,
        data_vmsize as u64,
        data_start as u64,
        data_len as u64,
        3,
        3,
        &[Section {
            name: b"__data",
            addr: BASE + data_start as u64,
            size: data_len as u64,
            offset: data_start as u32,
            align: 3,
            flags: 0,
        }],
    );

    // LC_LOAD_DYLINKER: `/usr/lib/dyld`, padded to a multiple of 8.
    let dylinker = b"/usr/lib/dyld\0";
    let mut padded = dylinker.len() + 12;
    while padded % 8 != 0 {
        padded += 1;
    }
    file.extend_from_slice(&LC_LOAD_DYLINKER.to_le_bytes());
    file.extend_from_slice(&(padded as u32).to_le_bytes());
    file.extend_from_slice(&12u32.to_le_bytes()); // name offset
    file.extend_from_slice(dylinker);
    while file.len() < 32 + 72 + 232 + 152 + padded {
        file.push(0);
    }

    // LC_VERSION_MIN_MACOSX: version 10.14, sdk 10.14.
    file.extend_from_slice(&LC_VERSION_MIN_MACOSX.to_le_bytes());
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&0x000A_0E00u32.to_le_bytes());
    file.extend_from_slice(&0x000A_0E00u32.to_le_bytes());

    // LC_MAIN: entry file offset and the default stack size (0).
    let entry = text_start as u64 + image.entry;
    file.extend_from_slice(&LC_MAIN.to_le_bytes());
    file.extend_from_slice(&24u32.to_le_bytes());
    file.extend_from_slice(&entry.to_le_bytes());
    file.extend_from_slice(&0u64.to_le_bytes());

    debug_assert_eq!(file.len(), text_start);
    file.extend_from_slice(&image.text);
    while file.len() < data_start {
        file.push(0);
    }
    file.extend_from_slice(&image.data);
    file
}

struct Section {
    name: &'static [u8],
    addr: u64,
    size: u64,
    offset: u32,
    align: u32,
    flags: u32,
}

#[allow(clippy::too_many_arguments)]
fn segment_command(
    file: &mut Vec<u8>,
    segname: &str,
    vmaddr: u64,
    vmsize: u64,
    fileoff: u64,
    filesize: u64,
    maxprot: u32,
    initprot: u32,
    sections: &[Section],
) {
    let cmdsize = 72 + 80 * sections.len() as u32;
    file.extend_from_slice(&LC_SEGMENT_64.to_le_bytes());
    file.extend_from_slice(&cmdsize.to_le_bytes());
    push_name(file, segname.as_bytes());
    file.extend_from_slice(&vmaddr.to_le_bytes());
    file.extend_from_slice(&vmsize.to_le_bytes());
    file.extend_from_slice(&fileoff.to_le_bytes());
    file.extend_from_slice(&filesize.to_le_bytes());
    file.extend_from_slice(&maxprot.to_le_bytes());
    file.extend_from_slice(&initprot.to_le_bytes());
    file.extend_from_slice(&(sections.len() as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes()); // flags
    for section in sections {
        push_name(file, section.name);
        push_name(file, segname.as_bytes());
        file.extend_from_slice(&section.addr.to_le_bytes());
        file.extend_from_slice(&section.size.to_le_bytes());
        file.extend_from_slice(&section.offset.to_le_bytes());
        file.extend_from_slice(&section.align.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes()); // reloff
        file.extend_from_slice(&0u32.to_le_bytes()); // nreloc
        file.extend_from_slice(&section.flags.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes()); // reserved1
        file.extend_from_slice(&0u32.to_le_bytes()); // reserved2
    }
}

/// A 16-byte name field, zero-padded.
fn push_name(file: &mut Vec<u8>, name: &[u8]) {
    let mut field = [0u8; 16];
    let len = name.len().min(16);
    field[..len].copy_from_slice(&name[..len]);
    file.extend_from_slice(&field);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::x86_64::compile;
    use crate::runtime::Target;

    fn image_for(source: &str) -> Image {
        let tokens = crate::frontend::lexer::lex(source).expect("lex");
        let stmts = crate::frontend::parser::parse(&tokens).expect("parse");
        let hir = crate::ir::lower::hir(&stmts);
        let program = crate::ir::lower::mir(&hir).expect("mir");
        compile(&program, Target::MacX86_64).expect("code")
    }

    #[test]
    fn the_header_is_a_64_bit_x86_64_executable() {
        let mut image = image_for("\"hi\" ကို ဖော်ပြပါ။");
        let file = Macho.write(&mut image).expect("macho");
        assert_eq!(&file[0..4], &0xFEED_FACFu32.to_le_bytes());
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()), CPU_TYPE_X86_64);
        assert_eq!(u32::from_le_bytes(file[12..16].try_into().unwrap()), MH_EXECUTE);
        assert_eq!(u32::from_le_bytes(file[16..20].try_into().unwrap()), 6, "ncmds");
        assert_eq!(u32::from_le_bytes(file[20..24].try_into().unwrap()), 528, "sizeofcmds");
    }

    #[test]
    fn the_entry_point_is_inside_the_text_section() {
        let mut image = image_for("1 ကို ဖော်ပြပါ။");
        let file = Macho.write(&mut image).expect("macho");
        // LC_MAIN is the last load command: 16 + 24 before the end of the
        // commands, and its entryoff is 8 bytes into it.
        let main_at = HEADER_AND_COMMANDS - 24;
        assert_eq!(
            u32::from_le_bytes(file[main_at..main_at + 4].try_into().unwrap()),
            LC_MAIN
        );
        let entry = u64::from_le_bytes(file[main_at + 8..main_at + 16].try_into().unwrap());
        assert_eq!(entry, HEADER_AND_COMMANDS as u64);
        assert!(file.windows(14).any(|w| w == b"/usr/lib/dyld\0"));
    }
}
