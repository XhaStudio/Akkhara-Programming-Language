//! A PE32+ console executable for Windows x86-64, written byte by byte.
//!
//! The Windows path needs no assembler or linker either: two sections hold the
//! code (read-execute) and the constant pool with the import table
//! (read-write). The image has a fixed base and no relocations, so the
//! absolute addresses the generator bakes in stay valid and the loader has
//! nothing to relocate.
//!
//! Layout: `[DOS stub][PE headers][.text][.idata]`.

use super::ObjectWriter;
use crate::backend::x86_64::{Image, Import};

/// Where the image is mapped; the code addresses are absolute.
pub(crate) const BASE: u64 = 0x1_4000_0000;
const HEADERS: usize = 0x200;
/// `.text` (the code) and `.idata` (constants, import slots, import table).
const TEXT_RVA: u32 = 0x1000;

/// Where `.idata` lands: the page after the code. The code has long outgrown
/// one page, so this is computed rather than fixed -- a fixed RVA would put the
/// section headers' virtual ranges on top of each other as soon as the runtime
/// grew, and the loader refuses such an image.
fn idata_rva(text_len: usize) -> u32 {
    TEXT_RVA + align(text_len, 0x1000) as u32
}

/// The PE32+ writer.
pub(crate) struct Pe;

impl ObjectWriter for Pe {
    fn write(&self, image: &mut Image) -> Result<Vec<u8>, String> {
        build(image)
    }
}

fn build(image: &mut Image) -> Result<Vec<u8>, String> {
    let data_rva = idata_rva(image.text.len());
    // The constants land at the start of `.idata`, so the data addresses the
    // code baked in are known before the file is built.
    image.patch(BASE + data_rva as u64);

    let mut idata = image.data.clone();
    let import = import_table(image, &mut idata, data_rva)?;

    let text_raw = align(image.text.len(), 0x200);
    let idata_raw = align(idata.len(), 0x200);
    let idata_offset = HEADERS + text_raw;
    let image_size = data_rva + align(idata.len(), 0x1000) as u32;
    let entry = TEXT_RVA + image.entry as u32;

    let mut file = vec![0u8; HEADERS];
    file[0] = b'M';
    file[1] = b'Z';
    put32(&mut file, 0x3C, 0x40); // e_lfanew
    file[0x40..0x44].copy_from_slice(b"PE\0\0");

    let coff = 0x44;
    put16(&mut file, coff, 0x8664); // machine: x86-64
    put16(&mut file, coff + 2, 2); // two sections
    put16(&mut file, coff + 16, 0xF0); // optional header size
    put16(&mut file, coff + 18, 0x0002 | 0x0001 | 0x0020); // executable, relocs stripped, large address aware

    let optional = coff + 20;
    put16(&mut file, optional, 0x20B); // PE32+
    put32(&mut file, optional + 4, text_raw as u32); // SizeOfCode
    put32(&mut file, optional + 8, idata_raw as u32); // SizeOfInitializedData
    put32(&mut file, optional + 16, entry); // AddressOfEntryPoint
    put32(&mut file, optional + 20, TEXT_RVA); // BaseOfCode
    put64(&mut file, optional + 24, BASE); // ImageBase
    put32(&mut file, optional + 32, 0x1000); // SectionAlignment
    put32(&mut file, optional + 36, 0x200); // FileAlignment
    put16(&mut file, optional + 40, 6); // MajorOperatingSystemVersion
    put16(&mut file, optional + 48, 6); // MajorSubsystemVersion
    put32(&mut file, optional + 56, image_size); // SizeOfImage
    put32(&mut file, optional + 60, HEADERS as u32); // SizeOfHeaders
    put16(&mut file, optional + 68, 3); // Subsystem: console
    put16(&mut file, optional + 70, 0x8100); // NX compatible, no dynamic base
    put64(&mut file, optional + 72, 0x10_0000); // SizeOfStackReserve
    put64(&mut file, optional + 80, 0x1000); // SizeOfStackCommit
    put64(&mut file, optional + 88, 0x10_0000); // SizeOfHeapReserve
    put64(&mut file, optional + 96, 0x1000); // SizeOfHeapCommit
    put32(&mut file, optional + 108, 16); // NumberOfRvaAndSizes
    let directories = optional + 112;
    put32(&mut file, directories + 8, import.0); // import directory RVA
    put32(&mut file, directories + 12, import.1); // and size

    let text_header = optional + 240;
    section(
        &mut file,
        text_header,
        ".text",
        image.text.len(),
        TEXT_RVA,
        text_raw,
        HEADERS,
        0x6000_0020, // code | execute | read
    );
    section(
        &mut file,
        text_header + 40,
        ".idata",
        idata.len(),
        data_rva,
        idata_raw,
        idata_offset,
        0xC000_0040, // initialized data | read | write
    );

    file.extend_from_slice(&image.text);
    file.resize(HEADERS + text_raw, 0);
    file.extend_from_slice(&idata);
    file.resize(idata_offset + idata_raw, 0);
    Ok(file)
}

/// One section header, 40 bytes.
fn section(
    file: &mut [u8],
    at: usize,
    name: &str,
    virtual_size: usize,
    virtual_address: u32,
    raw_size: usize,
    raw_offset: usize,
    characteristics: u32,
) {
    file[at..at + name.len()].copy_from_slice(name.as_bytes());
    put32(file, at + 8, virtual_size as u32);
    put32(file, at + 12, virtual_address);
    put32(file, at + 16, raw_size as u32);
    put32(file, at + 20, raw_offset as u32);
    put32(file, at + 36, characteristics);
}

/// Build one import descriptor per DLL over the slots the runtime reserved,
/// and return the directory's `(RVA, size)`.
///
/// `section` is the whole of `.idata`. The runtime reserves every slot before
/// it interns a string, so one DLL's slots are one contiguous run -- that run
/// is the DLL's `FirstThunk` array. The DLLs appear in the order their first
/// import does (`kernel32.dll` for the printers and the file library, then
/// `ws2_32.dll` for the sockets).
fn import_table(image: &Image, section: &mut Vec<u8>, base_rva: u32) -> Result<(u32, u32), String> {
    if image.imports.is_empty() {
        return Ok((0, 0));
    }

    // Group by DLL, keeping first-appearance order.
    let mut groups: Vec<(&'static str, Vec<&Import>)> = Vec::new();
    for import in &image.imports {
        match groups.iter_mut().find(|(dll, _)| *dll == import.dll) {
            Some((_, list)) => list.push(import),
            None => groups.push((import.dll, vec![import])),
        }
    }

    // Each group's slots must be that group's one contiguous IAT run.
    let mut iat_slots = Vec::with_capacity(groups.len());
    for (dll, list) in &groups {
        let first = list[0].slot;
        for (index, import) in list.iter().enumerate() {
            if import.slot != first + 8 * index as u32 {
                return Err(format!(
                    "internal: the \"{}\" import slots are not one contiguous array",
                    dll
                ));
            }
        }
        iat_slots.push(first);
    }

    // One lookup table per DLL, then the descriptor table, then the names.
    let mut ilt_offsets = Vec::with_capacity(groups.len());
    for (_, list) in &groups {
        align_to(section, 8);
        ilt_offsets.push(section.len());
        section.resize(section.len() + 8 * (list.len() + 1), 0);
    }
    align_to(section, 8);
    let descriptor_offset = section.len();
    // A descriptor is 20 bytes -- OriginalFirstThunk, TimeDateStamp,
    // ForwarderChain, Name, FirstThunk -- and an all-zero one ends the table.
    // (Forty bytes would leave the loader reading the second half of the first
    // descriptor as the terminator, so every later DLL would go unbound.)
    const DESCRIPTOR: usize = 20;
    section.resize(descriptor_offset + DESCRIPTOR * (groups.len() + 1), 0);

    let mut name_offsets: Vec<Vec<usize>> = Vec::with_capacity(groups.len());
    for (_, list) in &groups {
        let mut offsets = Vec::with_capacity(list.len());
        for import in list {
            align_to(section, 2);
            let offset = section.len();
            section.extend_from_slice(&0u16.to_le_bytes()); // hint
            section.extend_from_slice(import.name.as_bytes());
            section.push(0);
            offsets.push(offset);
        }
        name_offsets.push(offsets);
    }
    let mut dll_offsets = Vec::with_capacity(groups.len());
    for (dll, _) in &groups {
        let offset = section.len();
        section.extend_from_slice(dll.as_bytes());
        section.push(0);
        dll_offsets.push(offset);
    }

    // The IAT starts out holding the same hint/name RVAs as the lookup table,
    // the way a linker lays it out. This matters: the loader leaves an
    // all-zero slot unbound, so a zeroed IAT would leave every call jumping to
    // address zero.
    for group in 0..groups.len() {
        for (index, offset) in name_offsets[group].iter().enumerate() {
            let rva = (base_rva + *offset as u32) as u64;
            let at = ilt_offsets[group] + 8 * index;
            section[at..at + 8].copy_from_slice(&rva.to_le_bytes());
            let slot = iat_slots[group] as usize + 8 * index;
            section[slot..slot + 8].copy_from_slice(&rva.to_le_bytes());
        }
        let descriptor = descriptor_offset + DESCRIPTOR * group;
        let original_first_thunk = base_rva + ilt_offsets[group] as u32;
        let name = base_rva + dll_offsets[group] as u32;
        let iat = base_rva + iat_slots[group];
        section[descriptor..descriptor + 4].copy_from_slice(&original_first_thunk.to_le_bytes());
        section[descriptor + 12..descriptor + 16].copy_from_slice(&name.to_le_bytes());
        section[descriptor + 16..descriptor + 20].copy_from_slice(&iat.to_le_bytes());
    }

    Ok((
        base_rva + descriptor_offset as u32,
        (DESCRIPTOR * (groups.len() + 1)) as u32,
    ))
}

fn align(value: usize, to: usize) -> usize {
    ((value + to - 1) / to) * to
}

fn align_to(bytes: &mut Vec<u8>, to: usize) {
    while bytes.len() % to != 0 {
        bytes.push(0);
    }
}

fn put16(file: &mut [u8], at: usize, value: u16) {
    file[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(file: &mut [u8], at: usize, value: u32) {
    file[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(file: &mut [u8], at: usize, value: u64) {
    file[at..at + 8].copy_from_slice(&value.to_le_bytes());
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
        compile(&program, Target::WindowsX86_64).expect("code")
    }

    #[test]
    fn the_header_is_a_pe32_plus_console_image() {
        let mut image = image_for("\"hi\" ကို ဖော်ပြပါ။");
        let file = Pe.write(&mut image).expect("pe");
        assert_eq!(&file[0..2], b"MZ");
        assert_eq!(&file[0x40..0x44], b"PE\0\0");
        assert_eq!(u16::from_le_bytes([file[0x44], file[0x45]]), 0x8664);
        assert_eq!(u16::from_le_bytes([file[0x58], file[0x59]]), 0x20B);
        assert_eq!(u16::from_le_bytes([file[0x46], file[0x47]]), 2, "sections");
    }

    #[test]
    fn code_and_data_are_separate_sections() {
        let mut image = image_for("1 ကို ဖော်ပြပါ။");
        let file = Pe.write(&mut image).expect("pe");
        let text = 0x58 + 240;
        let idata = text + 40;
        assert_eq!(&file[text..text + 5], b".text");
        assert_eq!(&file[idata..idata + 6], b".idata");
        let text_flags = u32::from_le_bytes(file[text + 36..text + 40].try_into().unwrap());
        let idata_flags = u32::from_le_bytes(file[idata + 36..idata + 40].try_into().unwrap());
        assert_eq!(text_flags, 0x6000_0020);
        assert_eq!(idata_flags, 0xC000_0040);
    }

    #[test]
    fn a_request_program_imports_winhttp_on_windows() {
        let mut image = image_for(
            "request ကို သုံးပါ။\nrequest ၏ \"http://127.0.0.1:9/a\" ကို ဖော်ပြပါ။\n",
        );
        let file = Pe.write(&mut image).expect("pe");
        let dll = b"winhttp.dll\0";
        assert!(
            file.windows(dll.len()).any(|window| window == dll),
            "the image should import winhttp.dll"
        );
        for name in [
            "WinHttpOpen",
            "WinHttpConnect",
            "WinHttpOpenRequest",
            "WinHttpSendRequest",
            "WinHttpReceiveResponse",
            "WinHttpQueryHeaders",
            "WinHttpReadData",
            "WinHttpQueryDataAvailable",
            "WinHttpCloseHandle",
        ] {
            let wanted = format!("{name}\0");
            assert!(
                file.windows(wanted.len())
                    .any(|window| window == wanted.as_bytes()),
                "the image should import {name}"
            );
        }
        // The nine slots are one contiguous FirstThunk run.
        let slots: Vec<u32> = image
            .imports
            .iter()
            .filter(|import| import.dll == "winhttp.dll")
            .map(|import| import.slot)
            .collect();
        assert_eq!(slots.len(), 9);
        for (index, slot) in slots.iter().enumerate() {
            assert_eq!(*slot, slots[0] + 8 * index as u32);
        }
        // Three DLLs now: kernel32, ws2_32 and winhttp, plus the terminator.
        let directories = 0x58 + 112;
        let size = u32::from_le_bytes(file[directories + 12..directories + 16].try_into().unwrap());
        assert_eq!(size, 80);
    }

    #[test]
    fn a_plain_program_does_not_import_winhttp() {
        let mut image = image_for("1 ကို ဖော်ပြပါ။");
        let file = Pe.write(&mut image).expect("pe");
        assert!(
            !file.windows(12).any(|window| window == b"winhttp.dll\0"),
            "a program without request should not import winhttp.dll"
        );
    }

    #[test]
    fn the_import_directory_names_each_dll() {
        let mut image = image_for("1 ကို ဖော်ပြပါ။");
        let file = Pe.write(&mut image).expect("pe");
        for name in [&b"kernel32.dll\0"[..], &b"ws2_32.dll\0"[..]] {
            assert!(
                file.windows(name.len()).any(|window| window == name),
                "the image should import {}",
                String::from_utf8_lossy(name)
            );
        }
        let directories = 0x58 + 112;
        let rva = u32::from_le_bytes(file[directories + 8..directories + 12].try_into().unwrap());
        let size = u32::from_le_bytes(file[directories + 12..directories + 16].try_into().unwrap());
        assert!(
            rva >= idata_rva(image.text.len()),
            "import directory RVA {:#x}",
            rva
        );
        assert_eq!(size, 60, "two 20-byte descriptors plus their terminator");
    }
}
