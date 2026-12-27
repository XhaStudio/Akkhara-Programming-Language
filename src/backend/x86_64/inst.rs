//! Target instructions for x86-64: what instruction selection chooses.
//!
//! Selection pushes [`Inst`] values into a [`Code`] buffer. No bytes are
//! written here; [`super::encode`] turns the buffer into machine code in a
//! second step. Labels and data-address fixups are kept as instructions too,
//! so the encoder resolves them once every instruction's size is known.

/// Registers, in x86 encoding order.
pub(crate) const RAX: u8 = 0;
pub(crate) const RCX: u8 = 1;
pub(crate) const RDX: u8 = 2;
pub(crate) const RBP: u8 = 5;
pub(crate) const RSI: u8 = 6;
pub(crate) const RDI: u8 = 7;
pub(crate) const R8: u8 = 8;
pub(crate) const R9: u8 = 9;
pub(crate) const R10: u8 = 10;
pub(crate) const R11: u8 = 11;

/// SSE registers, in x86 encoding order. The native slice uses two: the
/// accumulator and the second operand of a float operation.
pub(crate) const XMM0: u8 = 0;
pub(crate) const XMM1: u8 = 1;
pub(crate) const XMM2: u8 = 2;

// Condition codes for `setcc` / `jcc`.
pub(crate) const CC_E: u8 = 0x4;
pub(crate) const CC_NE: u8 = 0x5;
pub(crate) const CC_L: u8 = 0xC;
pub(crate) const CC_GE: u8 = 0xD;
pub(crate) const CC_LE: u8 = 0xE;
pub(crate) const CC_G: u8 = 0xF;
pub(crate) const CC_NS: u8 = 0x9;
pub(crate) const CC_B: u8 = 0x2;
pub(crate) const CC_BE: u8 = 0x6;
pub(crate) const CC_A: u8 = 0x7;
pub(crate) const CC_AE: u8 = 0x3;
/// Parity: set when the comparison was unordered (a NaN was involved).
pub(crate) const CC_P: u8 = 0xA;

/// One selected x86-64 instruction.
#[derive(Debug, Clone)]
pub(crate) enum Inst {
    MovImm64 { reg: u8, value: u64 },
    MovImm32 { reg: u8, value: i32 },
    MovImm32Zero { reg: u8, value: u32 },
    MovRr { dst: u8, src: u8 },
    Load { dst: u8, disp: i32 },
    Store { disp: i32, src: u8 },
    LoadRsp { dst: u8, disp: u8 },
    StoreRsp { disp: u8, src: u8 },
    LoadRsp32 { dst: u8, disp: i32 },
    StoreRsp32 { disp: i32, src: u8 },
    RepMovsb,
    RepStosb,
    LeaDisp8 { dst: u8, base: u8, disp: i8 },
    LoadPtr { dst: u8, src: u8 },
    StorePtr { ptr: u8, src: u8 },
    LoadU32 { dst: u8, base: u8 },
    LoadU16 { dst: u8, base: u8 },
    LoadPtrDisp32 { dst: u8, base: u8, disp: i32 },
    StorePtrDisp32 { base: u8, disp: i32, src: u8 },
    CmpImm32 { dst: u8, value: i32 },
    StoreByte { ptr: u8, src: u8 },
    StoreByteImm { ptr: u8, value: u8 },
    AddRr { dst: u8, src: u8 },
    SubRr { dst: u8, src: u8 },
    ImulRr { dst: u8, src: u8 },
    AddImm8 { dst: u8, value: i8 },
    SubImm8 { dst: u8, value: i8 },
    OrRr { dst: u8, src: u8 },
    LoadByteIndex { dst: u8, base: u8, index: u8 },
    StoreByteIndex { base: u8, index: u8, src: u8 },
    AndRr { dst: u8, src: u8 },
    CmpRr { lhs: u8, rhs: u8 },
    TestRr { lhs: u8, rhs: u8 },
    XorRr { lhs: u8, rhs: u8 },
    Neg { reg: u8 },
    Cqo,
    Idiv { reg: u8 },
    Div { reg: u8 },
    Setcc { cc: u8 },
    LeaDisp32 { dst: u8, base: u8, disp: i32 },
    AddImm32 { dst: u8, value: i32 },
    AndImm32 { dst: u8, value: i32 },
    SubImm32 { dst: u8, value: i32 },
    CmpImm8 { dst: u8, value: i8 },
    Inc { dst: u8 },
    ShlImm { dst: u8, value: u8 },
    ShrImm { dst: u8, value: u8 },
    ShlCl { dst: u8 },
    ShrCl { dst: u8 },
    MovqXmmGpr { xmm: u8, reg: u8 },
    MovqGprXmm { reg: u8, xmm: u8 },
    Addsd { dst: u8, src: u8 },
    Subsd { dst: u8, src: u8 },
    Mulsd { dst: u8, src: u8 },
    Divsd { dst: u8, src: u8 },
    Sqrtsd { dst: u8, src: u8 },
    Xorpd { dst: u8, src: u8 },
    Ucomisd { lhs: u8, rhs: u8 },
    FldRsp { disp: u8 },
    FstpRsp { disp: u8 },
    FstpSt0,
    FildRsp { disp: u8 },
    FaddpSt1,
    FmulpSt1,
    FxchSt1,
    Fscale,
    FnstcwRsp { disp: u8 },
    FldcwRsp { disp: u8 },
    Fprem,
    FnstswAx,
    TestAhImm8 { value: u8 },
    Cvtsi2sd { xmm: u8, reg: u8 },
    Cvttsd2si { reg: u8, xmm: u8 },
    Push { reg: u8 },
    Pop { reg: u8 },
    MovRbpRsp,
    Leave,
    Ret,
    SubRsp { amount: u32 },
    AddRsp { amount: u32 },
    CallRax,
    Rdtsc,
    Syscall,
    Dec { reg: u8 },
    StoreZeroRsp { disp: u8 },
    Ud2,
    Label { name: String },
    Jmp { name: String },
    Jcc { cc: u8, name: String },
    Call { name: String },
    LeaLabel { reg: u8, name: String },
    CallReg { reg: u8 },
    MovDataAddress { reg: u8, offset: u32 },
}

/// A buffer of selected target instructions.
pub(crate) struct Code {
    insts: Vec<Inst>,
}

impl Code {
    pub(crate) fn new() -> Code {
        Code { insts: Vec::new() }
    }

    pub(crate) fn mov_imm64(&mut self, reg: u8, value: u64) {
        self.insts.push(Inst::MovImm64 { reg, value });
    }

    pub(crate) fn mov_imm32(&mut self, reg: u8, value: i32) {
        self.insts.push(Inst::MovImm32 { reg, value });
    }

    pub(crate) fn mov_imm32_zero(&mut self, reg: u8, value: u32) {
        self.insts.push(Inst::MovImm32Zero { reg, value });
    }

    pub(crate) fn mov_rr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::MovRr { dst, src });
    }

    pub(crate) fn load(&mut self, dst: u8, disp: i32) {
        self.insts.push(Inst::Load { dst, disp });
    }

    pub(crate) fn store(&mut self, disp: i32, src: u8) {
        self.insts.push(Inst::Store { disp, src });
    }

    pub(crate) fn load_rsp(&mut self, dst: u8, disp: u8) {
        self.insts.push(Inst::LoadRsp { dst, disp });
    }

    pub(crate) fn store_rsp(&mut self, disp: u8, src: u8) {
        self.insts.push(Inst::StoreRsp { disp, src });
    }

    pub(crate) fn load_rsp32(&mut self, dst: u8, disp: i32) {
        self.insts.push(Inst::LoadRsp32 { dst, disp });
    }

    pub(crate) fn store_rsp32(&mut self, disp: i32, src: u8) {
        self.insts.push(Inst::StoreRsp32 { disp, src });
    }

    pub(crate) fn rep_movsb(&mut self) {
        self.insts.push(Inst::RepMovsb);
    }

    pub(crate) fn rep_stosb(&mut self) {
        self.insts.push(Inst::RepStosb);
    }

    pub(crate) fn lea_disp8(&mut self, dst: u8, base: u8, disp: i8) {
        self.insts.push(Inst::LeaDisp8 { dst, base, disp });
    }

    pub(crate) fn load_ptr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::LoadPtr { dst, src });
    }

    pub(crate) fn store_ptr(&mut self, ptr: u8, src: u8) {
        self.insts.push(Inst::StorePtr { ptr, src });
    }

    pub(crate) fn load_u32(&mut self, dst: u8, base: u8) {
        self.insts.push(Inst::LoadU32 { dst, base });
    }

    pub(crate) fn load_u16(&mut self, dst: u8, base: u8) {
        self.insts.push(Inst::LoadU16 { dst, base });
    }

    pub(crate) fn load_ptr_disp32(&mut self, dst: u8, base: u8, disp: i32) {
        self.insts.push(Inst::LoadPtrDisp32 { dst, base, disp });
    }

    pub(crate) fn store_ptr_disp32(&mut self, base: u8, disp: i32, src: u8) {
        self.insts.push(Inst::StorePtrDisp32 { base, disp, src });
    }

    pub(crate) fn cmp_imm32(&mut self, dst: u8, value: i32) {
        self.insts.push(Inst::CmpImm32 { dst, value });
    }

    pub(crate) fn store_byte(&mut self, ptr: u8, src: u8) {
        self.insts.push(Inst::StoreByte { ptr, src });
    }

    pub(crate) fn store_byte_imm(&mut self, ptr: u8, value: u8) {
        self.insts.push(Inst::StoreByteImm { ptr, value });
    }

    pub(crate) fn add_rr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::AddRr { dst, src });
    }

    pub(crate) fn sub_rr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::SubRr { dst, src });
    }

    pub(crate) fn imul_rr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::ImulRr { dst, src });
    }

    pub(crate) fn add_imm8(&mut self, dst: u8, value: i8) {
        self.insts.push(Inst::AddImm8 { dst, value });
    }

    pub(crate) fn sub_imm8(&mut self, dst: u8, value: i8) {
        self.insts.push(Inst::SubImm8 { dst, value });
    }

    pub(crate) fn or_rr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::OrRr { dst, src });
    }

    pub(crate) fn load_byte_index(&mut self, dst: u8, base: u8, index: u8) {
        self.insts.push(Inst::LoadByteIndex { dst, base, index });
    }

    pub(crate) fn store_byte_index(&mut self, base: u8, index: u8, src: u8) {
        self.insts.push(Inst::StoreByteIndex { base, index, src });
    }

    pub(crate) fn and_rr(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::AndRr { dst, src });
    }

    pub(crate) fn cmp_rr(&mut self, lhs: u8, rhs: u8) {
        self.insts.push(Inst::CmpRr { lhs, rhs });
    }

    pub(crate) fn test_rr(&mut self, lhs: u8, rhs: u8) {
        self.insts.push(Inst::TestRr { lhs, rhs });
    }

    pub(crate) fn xor_rr(&mut self, lhs: u8, rhs: u8) {
        self.insts.push(Inst::XorRr { lhs, rhs });
    }

    pub(crate) fn neg(&mut self, reg: u8) {
        self.insts.push(Inst::Neg { reg });
    }

    pub(crate) fn cqo(&mut self) {
        self.insts.push(Inst::Cqo);
    }

    pub(crate) fn idiv(&mut self, reg: u8) {
        self.insts.push(Inst::Idiv { reg });
    }

    pub(crate) fn div(&mut self, reg: u8) {
        self.insts.push(Inst::Div { reg });
    }

    pub(crate) fn setcc(&mut self, cc: u8) {
        self.insts.push(Inst::Setcc { cc });
    }

    pub(crate) fn lea_disp32(&mut self, dst: u8, base: u8, disp: i32) {
        self.insts.push(Inst::LeaDisp32 { dst, base, disp });
    }

    pub(crate) fn add_imm32(&mut self, dst: u8, value: i32) {
        self.insts.push(Inst::AddImm32 { dst, value });
    }

    pub(crate) fn and_imm32(&mut self, dst: u8, value: i32) {
        self.insts.push(Inst::AndImm32 { dst, value });
    }

    pub(crate) fn sub_imm32(&mut self, dst: u8, value: i32) {
        self.insts.push(Inst::SubImm32 { dst, value });
    }

    pub(crate) fn cmp_imm8(&mut self, dst: u8, value: i8) {
        self.insts.push(Inst::CmpImm8 { dst, value });
    }

    pub(crate) fn inc(&mut self, dst: u8) {
        self.insts.push(Inst::Inc { dst });
    }

    pub(crate) fn shl_imm(&mut self, dst: u8, value: u8) {
        self.insts.push(Inst::ShlImm { dst, value });
    }

    pub(crate) fn shr_imm(&mut self, dst: u8, value: u8) {
        self.insts.push(Inst::ShrImm { dst, value });
    }

    pub(crate) fn shl_cl(&mut self, dst: u8) {
        self.insts.push(Inst::ShlCl { dst });
    }

    pub(crate) fn shr_cl(&mut self, dst: u8) {
        self.insts.push(Inst::ShrCl { dst });
    }

    pub(crate) fn movq_xmm_gpr(&mut self, xmm: u8, reg: u8) {
        self.insts.push(Inst::MovqXmmGpr { xmm, reg });
    }

    pub(crate) fn movq_gpr_xmm(&mut self, reg: u8, xmm: u8) {
        self.insts.push(Inst::MovqGprXmm { reg, xmm });
    }

    pub(crate) fn addsd(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::Addsd { dst, src });
    }

    pub(crate) fn subsd(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::Subsd { dst, src });
    }

    pub(crate) fn mulsd(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::Mulsd { dst, src });
    }

    pub(crate) fn divsd(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::Divsd { dst, src });
    }

    pub(crate) fn sqrtsd(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::Sqrtsd { dst, src });
    }

    pub(crate) fn xorpd(&mut self, dst: u8, src: u8) {
        self.insts.push(Inst::Xorpd { dst, src });
    }

    pub(crate) fn ucomisd(&mut self, lhs: u8, rhs: u8) {
        self.insts.push(Inst::Ucomisd { lhs, rhs });
    }

    pub(crate) fn fld_rsp(&mut self, disp: u8) {
        self.insts.push(Inst::FldRsp { disp });
    }

    pub(crate) fn fstp_rsp(&mut self, disp: u8) {
        self.insts.push(Inst::FstpRsp { disp });
    }

    pub(crate) fn fild_rsp(&mut self, disp: u8) {
        self.insts.push(Inst::FildRsp { disp });
    }

    pub(crate) fn faddp_st1(&mut self) {
        self.insts.push(Inst::FaddpSt1);
    }

    pub(crate) fn fmulp_st1(&mut self) {
        self.insts.push(Inst::FmulpSt1);
    }

    pub(crate) fn fxch_st1(&mut self) {
        self.insts.push(Inst::FxchSt1);
    }

    pub(crate) fn fscale(&mut self) {
        self.insts.push(Inst::Fscale);
    }

    pub(crate) fn fnstcw_rsp(&mut self, disp: u8) {
        self.insts.push(Inst::FnstcwRsp { disp });
    }

    pub(crate) fn fldcw_rsp(&mut self, disp: u8) {
        self.insts.push(Inst::FldcwRsp { disp });
    }

    pub(crate) fn fstp_st0(&mut self) {
        self.insts.push(Inst::FstpSt0);
    }

    pub(crate) fn fprem(&mut self) {
        self.insts.push(Inst::Fprem);
    }

    pub(crate) fn fnstsw_ax(&mut self) {
        self.insts.push(Inst::FnstswAx);
    }

    pub(crate) fn test_ah_imm8(&mut self, value: u8) {
        self.insts.push(Inst::TestAhImm8 { value });
    }

    pub(crate) fn cvtsi2sd(&mut self, xmm: u8, reg: u8) {
        self.insts.push(Inst::Cvtsi2sd { xmm, reg });
    }

    pub(crate) fn cvttsd2si(&mut self, reg: u8, xmm: u8) {
        self.insts.push(Inst::Cvttsd2si { reg, xmm });
    }

    pub(crate) fn push(&mut self, reg: u8) {
        self.insts.push(Inst::Push { reg });
    }

    pub(crate) fn pop(&mut self, reg: u8) {
        self.insts.push(Inst::Pop { reg });
    }

    pub(crate) fn mov_rbp_rsp(&mut self) {
        self.insts.push(Inst::MovRbpRsp);
    }

    pub(crate) fn leave(&mut self) {
        self.insts.push(Inst::Leave);
    }

    pub(crate) fn ret(&mut self) {
        self.insts.push(Inst::Ret);
    }

    pub(crate) fn sub_rsp(&mut self, amount: u32) {
        self.insts.push(Inst::SubRsp { amount });
    }

    pub(crate) fn add_rsp(&mut self, amount: u32) {
        self.insts.push(Inst::AddRsp { amount });
    }

    pub(crate) fn call_rax(&mut self) {
        self.insts.push(Inst::CallRax);
    }

    pub(crate) fn rdtsc(&mut self) {
        self.insts.push(Inst::Rdtsc);
    }

    pub(crate) fn syscall(&mut self) {
        self.insts.push(Inst::Syscall);
    }

    pub(crate) fn dec(&mut self, reg: u8) {
        self.insts.push(Inst::Dec { reg });
    }

    pub(crate) fn store_zero_rsp(&mut self, disp: u8) {
        self.insts.push(Inst::StoreZeroRsp { disp });
    }

    pub(crate) fn ud2(&mut self) {
        self.insts.push(Inst::Ud2);
    }

    pub(crate) fn label(&mut self, name: &str) {
        self.insts.push(Inst::Label {
            name: name.to_string(),
        });
    }

    pub(crate) fn jmp(&mut self, name: &str) {
        self.insts.push(Inst::Jmp {
            name: name.to_string(),
        });
    }

    pub(crate) fn jcc(&mut self, cc: u8, name: &str) {
        self.insts.push(Inst::Jcc {
            cc,
            name: name.to_string(),
        });
    }

    pub(crate) fn call(&mut self, name: &str) {
        self.insts.push(Inst::Call {
            name: name.to_string(),
        });
    }

    pub(crate) fn lea_label(&mut self, reg: u8, name: &str) {
        self.insts.push(Inst::LeaLabel {
            reg,
            name: name.to_string(),
        });
    }

    pub(crate) fn call_reg(&mut self, reg: u8) {
        self.insts.push(Inst::CallReg { reg });
    }

    pub(crate) fn mov_data_address(&mut self, reg: u8, offset: u32) {
        self.insts.push(Inst::MovDataAddress { reg, offset });
    }

    /// Encode every selected instruction into machine bytes.
    pub(crate) fn finish(self) -> Result<(Vec<u8>, Vec<(usize, u32)>), String> {
        super::encode::encode(self.insts)
    }
}
