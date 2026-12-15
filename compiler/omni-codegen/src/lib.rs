//! Native Code Generation via Cranelift for Omni.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::immediates::Imm64;
use cranelift_codegen::ir::{types, AbiParam, StackSlot, StackSlotData, StackSlotKind};
use cranelift_codegen::ir::{
    ExternalName, GlobalValueData, InstBuilder, MemFlags, Signature, UserExternalName,
};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::HashMap;
use target_lexicon::Triple;

// Host-provided interpreter builtins that the native backend must implement
// directly instead of lowering to their trivial monomorphized bodies (which
// just return a literal 0). See `register_input_builtins` in omni-driver.
const BUILTIN_PRINT_INT: &str = "print_int";
const BUILTIN_INPUT_LEN: &str = "input_len";
const BUILTIN_INPUT_BYTE: &str = "input_byte";
const BUILTIN_INPUT_I64: &str = "input_i64";
const BUILTIN_READ_FILE_LEN: &str = "read_file_len";
const BUILTIN_READ_FILE_BYTE: &str = "read_file_byte";

const BUILTINS: &[&str] = &[
    BUILTIN_PRINT_INT,
    BUILTIN_INPUT_LEN,
    BUILTIN_INPUT_BYTE,
    BUILTIN_INPUT_I64,
    BUILTIN_READ_FILE_LEN,
    BUILTIN_READ_FILE_BYTE,
];

/// Handles for the host-provided builtins declared into the native object.
///
/// `input_len` needs no data object (its result is a constant), but
/// `input_byte` reads from the embedded source bytes and `print_int` writes
/// through libc `putchar` using in-generated-code decimal conversion (no
/// embedded format string). `read_file_*` builtins are not natively
/// implemented yet because `String` has no native ABI representation; they
/// lower to their "unreadable" defaults.
//
// On arm64 macOS PIC, a `symbol_value` reference to a data symbol goes through
// the Mach-O GOT (`ARM64_RELOC_GOT_LOAD_PAGE21/PAGEOFF12`), and Apple's ld64
// only binds GOT slots for fully-external symbols; `N_PEXT`/`Hidden`/`Local`
// slots stay unbound, so the linked binary reads zero/garbage from embedded
// data. `Linkage::Export` (fully external, dynamic) makes ld64 bind the GOT
// slot. On non-PIC targets absolute addressing is used, so linkage is harmless.
struct BuiltinState {
    /// Imported `putchar` for `print_int`, declared lazily on first use.
    putchar_func: Option<FuncId>,
    /// Embedded source bytes for `input_byte`.
    source_data: Option<DataId>,
    source_len: usize,
    /// Embedded `"r\0"` mode string for `fopen` in `read_file_len` /
    /// `read_file_byte`, declared lazily on first use.
    mode_data: Option<DataId>,
    /// Embedded path strings passed as string-literal arguments to
    /// `read_file_len` / `read_file_byte`, keyed by the path string.
    path_data: HashMap<String, DataId>,
}

impl BuiltinState {
    fn new(source_len: usize) -> Self {
        Self {
            putchar_func: None,
            source_data: None,
            source_len,
            mode_data: None,
            path_data: HashMap::new(),
        }
    }

    fn is_builtin(fn_name: &str) -> bool {
        BUILTINS.contains(&fn_name)
    }

    /// Lazily declare libc `putchar`. Called only when a `print_int` call
    /// site is actually emitted, so unused builtins leave no unresolved
    /// `putchar` import behind. `putchar(int) -> int` is a fixed-argument
    /// C function (not variadic), so its argument passing convention is the
    /// same on every platform including Apple ARM64 where variadic `printf`
    // passes arguments on the stack.
    fn ensure_putchar(&mut self, module: &mut ObjectModule) -> Result<FuncId, String> {
        if let Some(func) = self.putchar_func {
            return Ok(func);
        }
        let putchar_signature = {
            let mut sig = Signature::new(module.isa().default_call_conv());
            sig.params.push(AbiParam::new(types::I32)); // character to write
            sig.returns.push(AbiParam::new(types::I32)); // character written (ignored)
            sig
        };
        let func = module
            .declare_function("putchar", Linkage::Import, &putchar_signature)
            .map_err(|e| format!("Builtin declaration error: {}", e))?;
        self.putchar_func = Some(func);
        Ok(func)
    }

    /// Lazily declare the embedded `"r\0"` mode string used by `fopen` in
    /// `read_file_len` / `read_file_byte`. Declared only on first use so
    /// object files without `read_file` carry no unused data object.
    fn ensure_mode_string(&mut self, module: &mut ObjectModule) -> Result<DataId, String> {
        if let Some(data) = self.mode_data {
            return Ok(data);
        }
        let data = module
            .declare_data("__omni_mode_fopen", Linkage::Export, false, false)
            .map_err(|e| format!("Builtin data declaration error: {e}"))?;
        self.mode_data = Some(data);
        Ok(data)
    }

    /// Lazily declare the embedded path string (with null terminator) used by
    /// `read_file_len` / `read_file_byte` when the path is passed as a string
    /// literal. Declared only on first use per distinct path.
    fn ensure_path_data(
        &mut self,
        module: &mut ObjectModule,
        path: &str,
    ) -> Result<DataId, String> {
        if let Some(data) = self.path_data.get(path) {
            return Ok(*data);
        }
        let data_id = module
            .declare_data(
                &format!("__omni_path_{}", path.replace(|c: char| !c.is_alphanumeric(), "_")),
                Linkage::Export,
                false,
                false,
            )
            .map_err(|e| format!("Builtin data declaration error: {e}"))?;
        self.path_data.insert(path.to_string(), data_id);
        Ok(data_id)
    }
}
/// Compiles a fully qualified, concrete monomorphized program to a native object file.
/// This is the only source of native emission; frontend orchestration belongs to omni-driver.
fn native_abi_type_from_ty(
    tcx: &omni_mir::TyCtxt,
    ty: omni_mir::Ty,
    pointer_type: cranelift_codegen::ir::Type,
) -> Result<Option<cranelift_codegen::ir::Type>, String> {
    match tcx.get(ty) {
        omni_mir::TyKind::Unit => Ok(None),
        omni_mir::TyKind::Int
        | omni_mir::TyKind::Bool
        | omni_mir::TyKind::Byte
        | omni_mir::TyKind::Char => Ok(Some(types::I64)),
        omni_mir::TyKind::Float => Ok(Some(types::F64)),
        omni_mir::TyKind::FnPtr(_, _) => Ok(Some(pointer_type)),
        omni_mir::TyKind::Reference { .. } => {
            Err("Codegen error: reference ABI requires pointer storage and ownership lowering"
                .into())
        }
        other => Err(format!(
            "Codegen error: native backend does not yet support MIR ABI type {:?}",
            other
        )),
    }
}

/// Native storage class for a single MIR local.
///
/// Stage 4C boundary: scalar locals keep Cranelift SSA `Variable` storage and
/// the existing scalar execution path is untouched. Aggregate locals take
/// Cranelift `StackSlot` storage, and the slot's stored `TypeLayout` is the
/// single authority for every field/element offset derived from it. The stored
/// layout means projection walks never recompute offsets ad hoc.
#[derive(Debug, Clone)]
enum NativeStorage {
    /// Scalar local: an SSA value.
    Scalar(Variable),
    /// Aggregate local: a stack base address plus its layout.
    Aggregate { slot: StackSlot, layout: TypeLayout },
}

/// Stage 4C storage classification, decided by the concrete MIR type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StorageClass {
    Scalar,
    Aggregate,
}

/// Classifies a concrete MIR local type into Stage 4C native storage.
///
/// This is a function of the type, not of how the local happens to be used:
/// `Int`/`Float`/`Bool`/`Char`/`Byte` are scalar, `Tuple`/`Array`/struct types
/// are aggregate. `Unit` has no storage (`None`). Any type without a defined
/// native representation is rejected rather than given an invented one.
///
/// Aggregate function parameters and returns use the Stage 4E address-based
/// convention after local storage classification; the representation is
/// therefore still derived from the same concrete TargetLayout.
fn classify_local_storage(
    tcx: &omni_mir::TyCtxt,
    ty: omni_mir::Ty,
) -> Result<Option<StorageClass>, String> {
    match tcx.get(ty) {
        omni_mir::TyKind::Unit => Ok(None),
        omni_mir::TyKind::Int
        | omni_mir::TyKind::Bool
        | omni_mir::TyKind::Byte
        | omni_mir::TyKind::Char
        | omni_mir::TyKind::Float
        | omni_mir::TyKind::FnPtr(_, _) => Ok(Some(StorageClass::Scalar)),
        omni_mir::TyKind::Tuple(_)
        | omni_mir::TyKind::Array(..)
        | omni_mir::TyKind::Struct(..)
        | omni_mir::TyKind::String => Ok(Some(StorageClass::Aggregate)),
        other => Err(format!(
            "Codegen error: native backend does not yet support MIR storage type {:?}",
            other
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeParamAbi {
    Direct(cranelift_codegen::ir::Type),
    AggregateAddress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeReturnAbi {
    Unit,
    Direct(cranelift_codegen::ir::Type),
    AggregateAddress,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NativeFunctionAbi {
    return_abi: NativeReturnAbi,
    params: Vec<NativeParamAbi>,
}

/// Derives the backend-internal aggregate-capable calling convention from
/// concrete verified MIR.
///
/// This is deliberately not the stable external omni_v1 ABI. Aggregate
/// parameters are passed as pointers to storage and aggregate returns use a
/// hidden result pointer with no direct Cranelift return value.
fn native_function_abi(
    mir_func: &omni_mir::ir::MirFunction,
    source_def: &omni_mir::ast::GenericFnDef,
    tcx: &omni_mir::TyCtxt,
    layout: &TargetLayout<'_>,
    layout_workspace: &mut omni_mir::TyCtxt,
    pointer_type: cranelift_codegen::ir::Type,
) -> Result<NativeFunctionAbi, String> {
    if mir_func.params.len() != source_def.params.len() {
        return Err(format!(
            "Codegen error: MIR/source parameter count mismatch for '{}'",
            mir_func.name
        ));
    }

    let return_ty = mir_func.body.local_decls[mir_func.return_place].ty.ok_or_else(|| {
        format!(
            "Codegen error: return local {:?} has no type for '{}'",
            mir_func.return_place, mir_func.name
        )
    })?;
    ensure_source_mir_type_match(
        tcx,
        &source_def.return_type,
        return_ty,
        &format!("return type of '{}'", mir_func.name),
    )?;

    let return_abi = match tcx.get(return_ty) {
        omni_mir::TyKind::Unit => NativeReturnAbi::Unit,
        omni_mir::TyKind::Int
        | omni_mir::TyKind::Bool
        | omni_mir::TyKind::Byte
        | omni_mir::TyKind::Char
        | omni_mir::TyKind::Float
        | omni_mir::TyKind::FnPtr(_, _) => NativeReturnAbi::Direct(
            native_abi_type_from_ty(tcx, return_ty, pointer_type)?.ok_or_else(|| {
                format!("Codegen error: scalar return type for '{}' has no ABI type", mir_func.name)
            })?,
        ),
        omni_mir::TyKind::Tuple(_)
        | omni_mir::TyKind::Array(..)
        | omni_mir::TyKind::Struct(..)
        | omni_mir::TyKind::String => {
            layout.aggregate_layout(layout_workspace, return_ty).map_err(|e| {
                format!(
                    "Codegen error: aggregate return type of '{}' has no target layout: {}",
                    mir_func.name, e
                )
            })?;
            NativeReturnAbi::AggregateAddress
        }
        omni_mir::TyKind::Reference { .. } => {
            return Err(format!(
                "Codegen error: reference return type of '{}' requires pointer storage and ownership lowering",
                mir_func.name
            ));
        }
        other => {
            return Err(format!(
                "Codegen error: native backend does not yet support return ABI type {:?} in '{}'",
                other, mir_func.name
            ));
        }
    };

    let mut params = Vec::with_capacity(source_def.params.len());
    for (param_index, ((_, source_spec), &mir_param)) in
        source_def.params.iter().zip(&mir_func.params).enumerate()
    {
        let mir_ty = mir_func.body.local_decls[mir_param].ty.ok_or_else(|| {
            format!(
                "Codegen error: parameter local {:?} has no type for '{}'",
                mir_param, mir_func.name
            )
        })?;
        ensure_source_mir_type_match(
            tcx,
            source_spec,
            mir_ty,
            &format!("parameter {} of '{}'", param_index, mir_func.name),
        )?;

        let abi = match tcx.get(mir_ty) {
            omni_mir::TyKind::Unit => {
                return Err(format!(
                    "Codegen error: Unit parameter {} is not representable in native ABI for '{}'",
                    param_index, mir_func.name
                ));
            }
            omni_mir::TyKind::Int
            | omni_mir::TyKind::Bool
            | omni_mir::TyKind::Byte
            | omni_mir::TyKind::Char
            | omni_mir::TyKind::Float
            | omni_mir::TyKind::FnPtr(_, _) => NativeParamAbi::Direct(
                native_abi_type_from_ty(tcx, mir_ty, pointer_type)?.ok_or_else(|| {
                    format!(
                        "Codegen error: scalar parameter {} of '{}' has no ABI type",
                        param_index, mir_func.name
                    )
                })?,
            ),
            omni_mir::TyKind::Tuple(_)
            | omni_mir::TyKind::Array(..)
            | omni_mir::TyKind::Struct(..)
            | omni_mir::TyKind::String => {
                layout.aggregate_layout(layout_workspace, mir_ty).map_err(|e| {
                    format!(
                        "Codegen error: aggregate parameter {} of '{}' has no target layout: {}",
                        param_index, mir_func.name, e
                    )
                })?;
                NativeParamAbi::AggregateAddress
            }
            omni_mir::TyKind::Reference { .. } => {
                return Err(format!(
                    "Codegen error: reference parameter {} of '{}' requires pointer storage and ownership lowering",
                    param_index, mir_func.name
                ));
            }
            other => {
                return Err(format!(
                    "Codegen error: native backend does not yet support parameter {} ABI type {:?} in '{}'",
                    param_index, other, mir_func.name
                ));
            }
        };
        params.push(abi);
    }

    Ok(NativeFunctionAbi { return_abi, params })
}

fn signature_for_native_abi(module: &ObjectModule, abi: &NativeFunctionAbi) -> Signature {
    let pointer_type = module.isa().pointer_type();
    let mut sig = Signature::new(module.isa().default_call_conv());
    if matches!(abi.return_abi, NativeReturnAbi::AggregateAddress) {
        sig.params.push(AbiParam::new(pointer_type));
    }
    if let NativeReturnAbi::Direct(ty) = abi.return_abi {
        sig.returns.push(AbiParam::new(ty));
    }
    for param in &abi.params {
        sig.params.push(AbiParam::new(match param {
            NativeParamAbi::Direct(ty) => *ty,
            NativeParamAbi::AggregateAddress => pointer_type,
        }));
    }
    sig
}

fn ensure_source_mir_type_match(
    tcx: &omni_mir::TyCtxt,
    spec: &omni_mir::ast::TypeSpec,
    ty: omni_mir::Ty,
    context: &str,
) -> Result<(), String> {
    use omni_mir::ast::TypeSpec;
    use omni_mir::TyKind;

    // Structural agreement between the source declaration and the MIR type.
    // Agreement is semantic, not ABI representability: an aggregate matches
    // its identical aggregate here and is then rejected downstream by the ABI
    // gate with an ABI reason, rather than being misreported as a semantic
    // mismatch.
    fn matches(tcx: &omni_mir::TyCtxt, spec: &TypeSpec, ty: omni_mir::Ty) -> bool {
        match (spec, tcx.get(ty)) {
            (TypeSpec::Unit, TyKind::Unit)
            | (TypeSpec::Int, TyKind::Int)
            | (TypeSpec::Bool, TyKind::Bool)
            | (TypeSpec::Byte, TyKind::Byte)
            | (TypeSpec::Char, TyKind::Char)
            | (TypeSpec::Float, TyKind::Float) => true,
            (TypeSpec::Tuple(specs), TyKind::Tuple(tys)) => {
                specs.len() == tys.len()
                    && specs.iter().zip(tys.iter()).all(|(s, t)| matches(tcx, s, *t))
            }
            (TypeSpec::Array(spec, len), TyKind::Array(ty, length)) => {
                len == length && matches(tcx, spec, *ty)
            }
            (TypeSpec::Struct(spec_name, spec_args), TyKind::Struct(ty_name, ty_args)) => {
                spec_name == ty_name
                    && spec_args.len() == ty_args.len()
                    && spec_args.iter().zip(ty_args.iter()).all(|(s, t)| matches(tcx, s, *t))
            }
            (
                TypeSpec::Reference { lifetime, mutable, inner },
                TyKind::Reference {
                    lifetime: mir_lifetime,
                    mutable: mir_mutable,
                    inner: mir_inner,
                },
            ) => {
                lifetime == mir_lifetime
                    && mutable == mir_mutable
                    && matches(tcx, inner, *mir_inner)
            }
            _ => false,
        }
    }
    if matches(tcx, spec, ty) {
        Ok(())
    } else {
        Err(format!(
            "Codegen error: source/MIR semantic type mismatch for {}: source {:?}, MIR {:?}",
            context,
            spec,
            tcx.get(ty)
        ))
    }
}

/// Enforces MIR lowering semantic gate and MirVerifier before native emission.
pub fn compile_monomorphized_program(
    prog: &omni_mir::MonomorphizedProgram,
) -> Result<Vec<u8>, String> {
    compile_monomorphized_program_with_structs(prog, HashMap::new())
}

/// Enforces MIR lowering semantic gate and MirVerifier before native emission, with
/// struct declarations available for field-projection typing.
pub fn compile_monomorphized_program_with_structs(
    prog: &omni_mir::MonomorphizedProgram,
    struct_defs: HashMap<String, omni_mir::ast::StructDef>,
) -> Result<Vec<u8>, String> {
    let mut lowering = omni_mir::lower::LoweringContext::new();
    lowering.set_struct_defs(struct_defs);
    let mir_prog = lowering.lower_monomorphized_program(prog)?;
    // The monomorphized-program entry points are used by tests and by
    // tooling that has no host source; builtins then see an empty input.
    compile_verified_mir_program(prog, &mir_prog, &[])
}

/// Emit native code from a caller-supplied MIR program after independent verification.
///
/// `source_bytes` is the host program source made available to the
/// `input_len`/`input_byte` builtins (the same bytes the reference machine
/// sees via `set_source_bytes`). Builtins that read files are not yet natively
/// implemented because `String` has no native ABI representation, so they
/// lower to their "unreadable" defaults.
pub fn compile_verified_mir_program(
    prog: &omni_mir::MonomorphizedProgram,
    mir_prog: &omni_mir::ir::MirProgram,
    source_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    omni_verify::MirVerifier::verify_program(mir_prog)
        .map_err(|e| format!("Pre-codegen MIR verification failed: {}", e))?;
    if mir_prog.functions.is_empty() {
        return Err("Cannot compile empty MIR program".into());
    }
    compile_mir_program(prog, mir_prog, source_bytes)
}

fn compile_mir_program(
    prog: &omni_mir::MonomorphizedProgram,
    mir_prog: &omni_mir::ir::MirProgram,
    source_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let mut flag_builder = settings::builder();
    flag_builder.set("opt_level", "speed").map_err(|e| e.to_string())?;
    // Mach-O arm64 rejects absolute relocations in executable text segments
    // ("illegal text relocations"), so emit position-independent code there.
    // x86_64 macOS and all other targets use absolute relocations (fine for
    // executables), so PIC is gated to arm64 macOS only. The emitter targets
    // the host triple, so gate on target OS/arch.
    flag_builder
        .set(
            "is_pic",
            if cfg!(all(target_os = "macos", target_arch = "aarch64")) { "true" } else { "false" },
        )
        .map_err(|e| e.to_string())?;
    let isa = cranelift_codegen::isa::lookup(Triple::host())
        .map_err(|e| format!("Target ISA error: {}", e))?
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| format!("ISA build error: {}", e))?;

    let target_facts = TargetFacts::from_isa(&isa);
    let builder = ObjectBuilder::new(
        isa,
        "omni_module".to_string(),
        cranelift_module::default_libcall_names(),
    )
    .map_err(|e| format!("Object builder error: {}", e))?;
    let mut module = ObjectModule::new(builder);

    let mut builtins = BuiltinState::new(source_bytes.len());

    // Host-provided builtins that the native backend implements directly.
    // `putchar` is declared lazily on first `print_int` call so object files
    // without `print_int` carry no unresolved imports.
    // Builtins are skipped as regular functions below: their bodies are
    // trivial literals, and calls to them are lowered inline instead.
    if !source_bytes.is_empty() {
        builtins.source_data = Some(
            module
                .declare_data("__omni_source_bytes", Linkage::Export, false, false)
                .map_err(|e| format!("Builtin data declaration error: {}", e))?,
        );
    }

    let mut function_ids = std::collections::HashMap::new();

    // Stage 4C: TargetLayout is the single authority for aggregate size,
    // alignment and field/element offsets. `layout_tcx` is a workspace clone
    // of the program context: laying out a struct interns its substituted
    // field types, which needs `&mut`, while the MIR program itself is only
    // borrowed. Cloning preserves every existing `Ty` index, so types read
    // from `mir_prog.tcx` stay valid in the workspace.
    let layout_engine = TargetLayout::new(target_facts, &mir_prog.struct_defs);
    let mut layout_tcx = mir_prog.tcx.clone();

    // Precompute one concrete backend ABI for every function, then predeclare
    // every function with exactly that signature before emitting any body.
    // Host-provided builtins are skipped: they are not emitted as functions
    // and their calls are lowered inline.
    let pointer_type = module.isa().pointer_type();
    let mut function_abis = std::collections::HashMap::new();
    for mir_func in &mir_prog.functions {
        if BuiltinState::is_builtin(&mir_func.name) {
            continue;
        }
        let source_def =
            prog.functions.iter().find(|f| f.name == mir_func.name).ok_or_else(|| {
                format!("Codegen error: missing source function '{}'", mir_func.name)
            })?;
        let abi = native_function_abi(
            mir_func,
            source_def,
            &mir_prog.tcx,
            &layout_engine,
            &mut layout_tcx,
            pointer_type,
        )?;
        let sig = signature_for_native_abi(&module, &abi);
        let func_id = module
            .declare_function(&mir_func.name, Linkage::Export, &sig)
            .map_err(|e| format!("Function declaration error: {}", e))?;
        function_abis.insert(mir_func.name.clone(), abi);
        function_ids.insert(mir_func.name.clone(), func_id);
    }

    for mir_func in &mir_prog.functions {
        // Host-provided builtins are implemented inline at call sites, not
        // emitted as functions.
        if BuiltinState::is_builtin(&mir_func.name) {
            continue;
        }
        let func_id = *function_ids.get(&mir_func.name).ok_or_else(|| {
            format!("Codegen error: function '{}' was not predeclared", mir_func.name)
        })?;

        let abi = function_abis.get(&mir_func.name).ok_or_else(|| {
            format!("Codegen error: ABI for '{}' was not precomputed", mir_func.name)
        })?;
        let mut ctx = module.make_context();
        ctx.func.signature = signature_for_native_abi(&module, abi);
        let mut fn_builder_ctx = FunctionBuilderContext::new();
        let mut builder = FunctionBuilder::new(&mut ctx.func, &mut fn_builder_ctx);

        let mut cl_blocks = std::collections::HashMap::new();
        for (b_idx, _) in mir_func.body.blocks.iter().enumerate() {
            let cl_b = builder.create_block();
            cl_blocks.insert(b_idx, cl_b);
        }

        let entry_cl_block = *cl_blocks.get(&0).ok_or_else(|| {
            format!("Codegen error: function '{}' has no entry block", mir_func.name)
        })?;
        builder.append_block_params_for_function_params(entry_cl_block);
        builder.switch_to_block(entry_cl_block);

        // Stage 4C: storage is classified by concrete MIR type. Scalars keep
        // SSA Variables; aggregates take StackSlots sized and aligned by
        // TargetLayout. Unit has no storage.
        let mut storage = std::collections::HashMap::new();
        for (local_idx, local_decl) in mir_func.body.local_decls.iter().enumerate() {
            let local = omni_mir::ir::Local::from_usize(local_idx);
            let ty = local_decl
                .ty
                .ok_or_else(|| format!("Codegen error: MIR local {:?} has no type", local))?;
            match classify_local_storage(&mir_prog.tcx, ty)? {
                None => {}
                Some(StorageClass::Scalar) => {
                    let native_ty = native_abi_type_from_ty(&mir_prog.tcx, ty, pointer_type)?
                        .ok_or_else(|| {
                            format!(
                                "Codegen error: scalar local {:?} has no native value type",
                                local
                            )
                        })?;
                    let variable = Variable::from_u32(local_idx as u32);
                    builder.declare_var(variable, native_ty);
                    storage.insert(local, NativeStorage::Scalar(variable));
                }
                Some(StorageClass::Aggregate) => {
                    let layout =
                        layout_engine.aggregate_layout(&mut layout_tcx, ty).map_err(|e| {
                            format!(
                                "Codegen error: cannot lay out aggregate local {:?} in '{}': {}",
                                local, mir_func.name, e
                            )
                        })?;
                    if !layout.align.is_power_of_two() || layout.align == 0 {
                        return Err(format!(
                            "Codegen error: aggregate local {:?} in '{}' has non-power-of-two alignment {}",
                            local, mir_func.name, layout.align
                        ));
                    }
                    let size = u32::try_from(layout.size).map_err(|_| {
                        format!(
                            "Codegen error: aggregate local {:?} in '{}' exceeds the stack-slot size range",
                            local, mir_func.name
                        )
                    })?;
                    let slot = builder.create_sized_stack_slot(StackSlotData {
                        kind: StackSlotKind::ExplicitSlot,
                        size,
                        align_shift: layout.align.trailing_zeros() as u8,
                    });
                    storage.insert(local, NativeStorage::Aggregate { slot, layout });
                }
            }
        }

        let mut emitter = PlaceEmitter {
            tcx: &mir_prog.tcx,
            layout_workspace: &mut layout_tcx,
            struct_defs: &mir_prog.struct_defs,
            layout: &layout_engine,
            storage: &storage,
            body: &mir_func.body,
            func_name: &mir_func.name,
            pointer_type,
        };

        let mut abi_param_cursor = 0usize;
        let result_pointer = if matches!(abi.return_abi, NativeReturnAbi::AggregateAddress) {
            let value = *builder
                .block_params(entry_cl_block)
                .get(abi_param_cursor)
                .ok_or_else(|| {
                    format!(
                        "Codegen error: aggregate-returning function '{}' is missing its hidden result pointer",
                        mir_func.name
                    )
                })?;
            abi_param_cursor += 1;
            Some(value)
        } else {
            None
        };

        for (p_idx, &param_local) in mir_func.params.iter().enumerate() {
            let cl_val = *builder
                .block_params(entry_cl_block)
                .get(abi_param_cursor)
                .ok_or_else(|| {
                    format!(
                        "Codegen error: function '{}' has no Cranelift parameter for MIR parameter {}",
                        mir_func.name, p_idx
                    )
                })?;
            abi_param_cursor += 1;
            match abi.params.get(p_idx).ok_or_else(|| {
                format!(
                    "Codegen error: missing ABI entry for parameter {} of '{}'",
                    p_idx, mir_func.name
                )
            })? {
                NativeParamAbi::Direct(_) => {
                    let variable = match emitter.storage.get(&param_local) {
                        Some(NativeStorage::Scalar(variable)) => *variable,
                        _ => {
                            return Err(format!(
                                "Codegen error: scalar parameter local {:?} has no scalar native representation in '{}'",
                                param_local, mir_func.name
                            ));
                        }
                    };
                    builder.def_var(variable, cl_val);
                }
                NativeParamAbi::AggregateAddress => {
                    let site = resolve_aggregate_operand(
                        &mut emitter,
                        &omni_mir::ir::Operand::Copy(omni_mir::ir::Place::local(param_local)),
                        &format!("aggregate parameter {} of '{}'", p_idx, mir_func.name),
                    )?;
                    copy_aggregate_from_pointer(
                        &mut builder,
                        &mut emitter,
                        &site,
                        cl_val,
                        &format!(
                            "initialization of aggregate parameter {} in '{}'",
                            p_idx, mir_func.name
                        ),
                    )?;
                }
            }
        }

        for (b_idx, mir_block) in mir_func.body.blocks.iter().enumerate() {
            let cl_b = *cl_blocks
                .get(&b_idx)
                .ok_or_else(|| format!("Codegen error: missing Cranelift block {}", b_idx))?;
            if b_idx != 0 {
                builder.switch_to_block(cl_b);
            }

            for stmt in &mir_block.statements {
                match stmt {
                    omni_mir::ir::Statement::Assign(place, rval) => {
                        emit_assign(
                            &mut builder,
                            &mut emitter,
                            &mut module,
                            place,
                            rval,
                            &function_abis,
                        )?;
                    }
                    omni_mir::ir::Statement::Assume(_) | omni_mir::ir::Statement::Drop(_) => {}
                    omni_mir::ir::Statement::BoundsCheck { index, length } => {
                        // Generate runtime bounds check: trap if index >= 0 && index < length is false
                        let storage = emitter.storage.get(index).ok_or_else(|| {
                            format!(
                                "Codegen error: bounds check index local {:?} has no storage",
                                index
                            )
                        })?;
                        let index_val = match storage {
                            NativeStorage::Scalar(variable) => builder.use_var(*variable),
                            NativeStorage::Aggregate { .. } => {
                                return Err(
                                    "Codegen error: bounds check index must be scalar".to_string()
                                );
                            }
                        };

                        // Check if index >= 0
                        let is_non_negative = builder.ins().icmp_imm(
                            cranelift_codegen::ir::condcodes::IntCC::SignedGreaterThanOrEqual,
                            index_val,
                            0,
                        );

                        // Check if index < length
                        let is_less_than_length = builder.ins().icmp_imm(
                            cranelift_codegen::ir::condcodes::IntCC::SignedLessThan,
                            index_val,
                            *length as i64,
                        );

                        // Both conditions must be true: index >= 0 && index < length
                        let is_valid = builder.ins().band(is_non_negative, is_less_than_length);

                        // Trap if the index is out of bounds
                        let valid_block = builder.create_block();
                        let trap_block = builder.create_block();

                        builder.ins().brif(is_valid, valid_block, &[], trap_block, &[]);
                        builder.switch_to_block(trap_block);
                        builder.ins().trap(cranelift_codegen::ir::TrapCode::User(1));
                        builder.switch_to_block(valid_block);
                    }
                }
            }

            let term = mir_block.terminator.as_ref().ok_or_else(|| {
                format!(
                    "Codegen error: MIR block {:?} in '{}' is unterminated",
                    b_idx, mir_func.name
                )
            })?;

            match term {
                omni_mir::ir::Terminator::Return => match abi.return_abi {
                    NativeReturnAbi::Unit => {
                        builder.ins().return_(&[]);
                    }
                    NativeReturnAbi::Direct(_) => {
                        let variable = match emitter.storage.get(&mir_func.return_place) {
                            Some(NativeStorage::Scalar(variable)) => *variable,
                            _ => {
                                return Err(format!(
                                    "Codegen error: scalar return local {:?} has no scalar native representation in '{}'",
                                    mir_func.return_place, mir_func.name
                                ));
                            }
                        };
                        let ret_val = builder.use_var(variable);
                        builder.ins().return_(&[ret_val]);
                    }
                    NativeReturnAbi::AggregateAddress => {
                        let result_pointer = result_pointer.ok_or_else(|| {
                            format!(
                                "Codegen error: aggregate-returning function '{}' lost its hidden result pointer",
                                mir_func.name
                            )
                        })?;
                        let site = resolve_aggregate_operand(
                            &mut emitter,
                            &omni_mir::ir::Operand::Copy(omni_mir::ir::Place::local(
                                mir_func.return_place,
                            )),
                            &format!("aggregate return of '{}'", mir_func.name),
                        )?;
                        copy_aggregate_to_pointer(
                            &mut builder,
                            &mut emitter,
                            &site,
                            result_pointer,
                            &format!("aggregate return of '{}'", mir_func.name),
                        )?;
                        builder.ins().return_(&[]);
                    }
                },
                omni_mir::ir::Terminator::Goto(target) => {
                    let target_cl = *cl_blocks.get(&target.index()).ok_or_else(|| {
                        format!("Codegen error: undefined goto target {:?}", target)
                    })?;
                    builder.ins().jump(target_cl, &[]);
                }
                omni_mir::ir::Terminator::SwitchInt { discr, targets, otherwise } => {
                    let discr_val = lower_operand_to_cl(
                        &mut builder,
                        &mut emitter,
                        &mut module,
                        &function_abis,
                        discr,
                    )?;
                    let otherwise_cl = *cl_blocks.get(&otherwise.index()).ok_or_else(|| {
                        format!("Codegen error: undefined switch target {:?}", otherwise)
                    })?;
                    let mut switch = cranelift_frontend::Switch::new();
                    for (val, t_block) in targets {
                        let target_cl = *cl_blocks.get(&t_block.index()).ok_or_else(|| {
                            format!("Codegen error: undefined switch target {:?}", t_block)
                        })?;
                        switch.set_entry(u128::from(*val), target_cl);
                    }
                    switch.emit(&mut builder, discr_val, otherwise_cl);
                }
                omni_mir::ir::Terminator::SwitchEnum { enum_name, .. } => {
                    return Err(format!(
                        "Codegen error: enum match dispatch for '{}' requires target tagged-layout metadata",
                        enum_name
                    ));
                }
                omni_mir::ir::Terminator::Call { func, args, destination, target, cleanup } => {
                    if cleanup.is_some() {
                        return Err(format!(
                            "Codegen error: call in '{}' has an unsupported cleanup/unwind edge",
                            mir_func.name
                        ));
                    }
                    let fn_name_opt = match func {
                        omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::FnRef(name)) => {
                            Some(name.clone())
                        }
                        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => {
                            // Indirect call: function pointer loaded from a place.
                            let callee_ty = emitter.body.local_decls[place.local]
                                    .ty
                                    .ok_or_else(|| {
                                        format!(
                                            "Codegen error: indirect call target local {:?} has no type",
                                            place.local
                                        )
                                    })?;

                            let (param_types, return_type) =
                                    match emitter.tcx.get(callee_ty) {
                                        omni_mir::TyKind::FnPtr(pt, rt) =>
                                            (pt.clone(), *rt),
                                        other => {
                                            return Err(format!(
                                                "Codegen error: indirect call target in '{}' is not a FnPtr type, got {:?}",
                                                mir_func.name, other
                                            ))
                                        }
                                    };

                            // Build the ABI from the FnPtr type.
                            let mut param_abis = Vec::new();
                            for pt in &param_types {
                                param_abis.push(
                                        NativeParamAbi::Direct(
                                            native_abi_type_from_ty(&mir_prog.tcx, *pt, pointer_type)?
                                                .ok_or_else(|| {
                                                    format!(
                                                        "Codegen error: indirect call parameter type {:?} has no ABI type",
                                                        pt
                                                    )
                                                })?,
                                        ),
                                    );
                            }

                            let return_abi =
                                    match emitter.tcx.get(return_type) {
                                        omni_mir::TyKind::Unit => NativeReturnAbi::Unit,
                                        omni_mir::TyKind::Int
                                        | omni_mir::TyKind::Bool
                                        | omni_mir::TyKind::Byte
                                        | omni_mir::TyKind::Char
                                        | omni_mir::TyKind::Float => NativeReturnAbi::Direct(
                                            native_abi_type_from_ty(
                                                &mir_prog.tcx,
                                                return_type,
                                                pointer_type,
                                            )?
                                            .ok_or_else(|| {
                                                format!(
                                                    "Codegen error: indirect call scalar return type {:?} has no ABI type",
                                                    return_type
                                                )
                                            })?,
                                        ),
                                        omni_mir::TyKind::Reference { .. } => {
                                            NativeReturnAbi::Direct(
                                                native_abi_type_from_ty(&mir_prog.tcx, return_type, pointer_type)?
                                                    .ok_or_else(|| {
                                                        format!(
                                                            "Codegen error: indirect call return type {:?} has no ABI type",
                                                            return_type
                                                        )
                                                    })?,
                                            )
                                        }
                                        omni_mir::TyKind::FnPtr(_, _) => {
                                            NativeReturnAbi::Direct(
                                                native_abi_type_from_ty(&mir_prog.tcx, return_type, pointer_type)?
                                                    .ok_or_else(|| {
                                                        format!(
                                                            "Codegen error: indirect call return type {:?} has no ABI type",
                                                            return_type
                                                        )
                                                    })?,
                                            )
                                        }
                                        omni_mir::TyKind::Tuple(_)
                                        | omni_mir::TyKind::Array(..)
                                        | omni_mir::TyKind::Struct(..) => {
                                            layout_engine
                                                .aggregate_layout(emitter.layout_workspace, return_type)
                                                .map_err(|e| {
                                                    format!(
                                                        "Codegen error: aggregate return type of indirect call in '{}' has no target layout: {}",
                                                        mir_func.name, e
                                                    )
                                                })?;
                                            NativeReturnAbi::AggregateAddress
                                        }
                                        other => {
                                            return Err(format!(
                                                "Codegen error: indirect call return type {:?} requires pointer storage and ownership lowering in '{}'",
                                                other, mir_func.name
                                            ))
                                        }
                                    };

                            let callee_abi = NativeFunctionAbi { return_abi, params: param_abis };

                            // Load the function pointer value from the place.
                            let ptr_val = lower_operand_to_cl(
                                &mut builder,
                                &mut emitter,
                                &mut module,
                                &function_abis,
                                &omni_mir::ir::Operand::Copy(place.clone()),
                            )?;

                            // Build call args from operand args.
                            let mut call_args = Vec::with_capacity(args.len());
                            for arg in args {
                                let value = lower_operand_to_cl(
                                    &mut builder,
                                    &mut emitter,
                                    &mut module,
                                    &function_abis,
                                    arg,
                                )?;
                                call_args.push(value);
                            }

                            // Build signature and import it into the function's signature map.
                            let sig = signature_for_native_abi(&module, &callee_abi);
                            let sig_id = builder.func.dfg.signatures.push(sig);
                            let call_inst =
                                builder.ins().call_indirect(sig_id, ptr_val, &call_args);
                            let results = builder.inst_results(call_inst);

                            // Handle return values based on return_abi.
                            match &callee_abi.return_abi {
                                NativeReturnAbi::AggregateAddress => {
                                    if destination.is_some() {
                                        return Err(format!(
                                                "Codegen error: aggregate-returning indirect call '{}' requires no destination",
                                                mir_func.name
                                            ));
                                    }
                                    // Jump to the call target block.
                                    let target_cl =
                                        *cl_blocks.get(&target.index()).ok_or_else(|| {
                                            format!(
                                                "Codegen error: undefined call target {:?}",
                                                target
                                            )
                                        })?;
                                    builder.ins().jump(target_cl, &[]);
                                }
                                NativeReturnAbi::Direct(_) => {
                                    if destination.is_none() {
                                        return Err(format!(
                                                "Codegen error: direct-value returning indirect call '{}' requires a destination",
                                                mir_func.name
                                            ));
                                    }
                                    if results.len() != 1 {
                                        return Err(format!(
                                                "Codegen error: direct-value returning indirect call '{}' expected 1 result, got {}",
                                                mir_func.name, results.len()
                                            ));
                                    }
                                    // Store result into destination local.
                                    let dest_local = destination.as_ref().unwrap().local;
                                    if let Some(NativeStorage::Scalar(variable)) =
                                        emitter.storage.get(&dest_local)
                                    {
                                        builder.def_var(*variable, results[0]);
                                    } else {
                                        return Err(format!(
                                                "Codegen error: indirect call '{}' destination has no scalar storage",
                                                mir_func.name
                                            ));
                                    }
                                    // Jump to the call target block.
                                    let target_cl =
                                        *cl_blocks.get(&target.index()).ok_or_else(|| {
                                            format!(
                                                "Codegen error: undefined call target {:?}",
                                                target
                                            )
                                        })?;
                                    builder.ins().jump(target_cl, &[]);
                                }
                                NativeReturnAbi::Unit => {
                                    if !results.is_empty() {
                                        return Err(format!(
                                                "Codegen error: unit-returning indirect call '{}' unexpectedly produced results",
                                                mir_func.name
                                            ));
                                    }
                                    // Jump to the call target block.
                                    let target_cl =
                                        *cl_blocks.get(&target.index()).ok_or_else(|| {
                                            format!(
                                                "Codegen error: undefined call target {:?}",
                                                target
                                            )
                                        })?;
                                    builder.ins().jump(target_cl, &[]);
                                }
                            }
                            None
                        }
                        _ => {
                            return Err(
                                "Indirect function calls not yet supported in Cranelift emission"
                                    .into(),
                            )
                        }
                    };
                    let fn_name = match fn_name_opt {
                        Some(name) => name,
                        None => continue,
                    };

                    // Host-provided builtins are implemented natively instead of
                    // being lowered as ordinary functions whose monomorphized
                    // bodies just return a literal 0. Their call sites are
                    // lowered inline and execution continues at `target`.
                    if BuiltinState::is_builtin(&fn_name) {
                        emit_builtin_call(
                            &mut builder,
                            &mut module,
                            &mut emitter,
                            &mut builtins,
                            &fn_name,
                            args.as_slice(),
                            destination.clone(),
                        )?;
                        let target_cl = *cl_blocks.get(&target.index()).ok_or_else(|| {
                            format!("Codegen error: undefined call target {:?}", target)
                        })?;
                        builder.ins().jump(target_cl, &[]);
                        continue;
                    }
                    let source_callee =
                        prog.functions.iter().find(|f| f.name == *fn_name).ok_or_else(|| {
                            format!("Codegen error: call target '{}' not found", fn_name)
                        })?;
                    if args.len() != source_callee.params.len() {
                        return Err(format!(
                            "Codegen error: call '{}' expected {} arguments, found {}",
                            fn_name,
                            source_callee.params.len(),
                            args.len()
                        ));
                    }

                    let callee_abi = function_abis.get(&fn_name).ok_or_else(|| {
                        format!("Codegen error: ABI for callee '{}' was not precomputed", fn_name)
                    })?;
                    if args.len() != callee_abi.params.len() {
                        return Err(format!(
                            "Codegen error: call '{}' ABI parameter count mismatch: expected {}, found {}",
                            fn_name,
                            callee_abi.params.len(),
                            args.len()
                        ));
                    }

                    let mut call_args = Vec::with_capacity(args.len() + 1);
                    if matches!(callee_abi.return_abi, NativeReturnAbi::AggregateAddress) {
                        let destination = destination.as_ref().ok_or_else(|| {
                            format!(
                                "Codegen error: aggregate-returning call '{}' requires a destination",
                                fn_name
                            )
                        })?;
                        let result_site = resolve_aggregate_operand(
                            &mut emitter,
                            &omni_mir::ir::Operand::Copy(destination.clone()),
                            &format!("aggregate call destination for '{}'", fn_name),
                        )?;
                        call_args.push(builder.ins().stack_addr(
                            emitter.pointer_type,
                            result_site.slot,
                            stack_offset(result_site.offset, emitter.func_name)?,
                        ));
                    }

                    for (arg_index, (arg, param_abi)) in
                        args.iter().zip(callee_abi.params.iter()).enumerate()
                    {
                        match param_abi {
                            NativeParamAbi::Direct(expected) => {
                                let value = lower_operand_to_cl(
                                    &mut builder,
                                    &mut emitter,
                                    &mut module,
                                    &function_abis,
                                    arg,
                                )?;
                                if builder.func.dfg.value_type(value) != *expected {
                                    return Err(format!(
                                        "Codegen error: call '{}' argument {} ABI type mismatch: expected {:?}, found {:?}",
                                        fn_name,
                                        arg_index,
                                        expected,
                                        builder.func.dfg.value_type(value)
                                    ));
                                }
                                call_args.push(value);
                            }
                            NativeParamAbi::AggregateAddress => {
                                let site = resolve_aggregate_operand(
                                    &mut emitter,
                                    arg,
                                    &format!("aggregate argument {} to '{}'", arg_index, fn_name),
                                )?;
                                call_args.push(builder.ins().stack_addr(
                                    emitter.pointer_type,
                                    site.slot,
                                    stack_offset(site.offset, emitter.func_name)?,
                                ));
                            }
                        }
                    }

                    let callee_id = *function_ids.get(&fn_name).ok_or_else(|| {
                        format!("Codegen error: callee '{}' was not predeclared", fn_name)
                    })?;
                    let local_callee = module.declare_func_in_func(callee_id, builder.func);
                    let call_inst = builder.ins().call(local_callee, &call_args);
                    let results = builder.inst_results(call_inst);

                    match (&callee_abi.return_abi, destination) {
                        (NativeReturnAbi::AggregateAddress, Some(_)) => {
                            if !results.is_empty() {
                                return Err(format!(
                                    "Codegen error: aggregate-returning call '{}' unexpectedly produced direct results",
                                    fn_name
                                ));
                            }
                        }
                        (NativeReturnAbi::AggregateAddress, None) => {
                            return Err(format!(
                                "Codegen error: aggregate-returning call '{}' requires a destination",
                                fn_name
                            ));
                        }
                        (NativeReturnAbi::Direct(_), Some(destination)) => {
                            if results.len() != 1 {
                                return Err(format!(
                                    "Codegen error: direct-value call '{}' result count mismatch for destination {:?}",
                                    fn_name, destination
                                ));
                            }
                            if !destination.is_local() {
                                return Err(format!(
                                    "Codegen error: direct-value call '{}' destination {:?} must be a whole scalar local",
                                    fn_name, destination
                                ));
                            }
                            let variable = match emitter.storage.get(&destination.local) {
                                Some(NativeStorage::Scalar(variable)) => *variable,
                                _ => {
                                    return Err(format!(
                                        "Codegen error: direct-value call '{}' destination {:?} has no scalar native storage",
                                        fn_name, destination
                                    ));
                                }
                            };
                            builder.def_var(variable, results[0]);
                        }
                        (NativeReturnAbi::Direct(_), None) => {
                            return Err(format!(
                                "Codegen error: value-returning call '{}' has no destination",
                                fn_name
                            ));
                        }
                        (NativeReturnAbi::Unit, Some(destination)) => {
                            return Err(format!(
                                "Codegen error: Unit-returning call '{}' unexpectedly has destination {:?}",
                                fn_name, destination
                            ));
                        }
                        (NativeReturnAbi::Unit, None) => {
                            if !results.is_empty() {
                                return Err(format!(
                                    "Codegen error: Unit-returning call '{}' unexpectedly produced results",
                                    fn_name
                                ));
                            }
                        }
                    }

                    let target_cl = *cl_blocks.get(&target.index()).ok_or_else(|| {
                        format!("Codegen error: undefined call target {:?}", target)
                    })?;
                    builder.ins().jump(target_cl, &[]);
                }
                omni_mir::ir::Terminator::Unreachable => {
                    builder.ins().trap(cranelift_codegen::ir::TrapCode::UnreachableCodeReached);
                }
            }
        }

        builder.seal_all_blocks();

        module
            .define_function(func_id, &mut ctx)
            .map_err(|e| format!("Function definition error: {}", e))?;
        module.clear_context(&mut ctx);
    }

    // Define the embedded data objects referenced by builtin call sites.
    if let Some(data_id) = builtins.source_data {
        let mut desc = DataDescription::new();
        desc.define(source_bytes.to_vec().into_boxed_slice());
        module
            .define_data(data_id, &desc)
            .map_err(|e| format!("Builtin data definition error: {}", e))?;
    }
    if let Some(data_id) = builtins.mode_data {
        let mut desc = DataDescription::new();
        desc.define(b"r\0".to_vec().into_boxed_slice());
        module
            .define_data(data_id, &desc)
            .map_err(|e| format!("Builtin data definition error: {}", e))?;
    }
    for (path, data_id) in &builtins.path_data {
        let mut desc = DataDescription::new();
        let mut bytes = path.as_bytes().to_vec();
        bytes.push(0); // null terminator
        desc.define(bytes.into_boxed_slice());
        module
            .define_data(*data_id, &desc)
            .map_err(|e| format!("Builtin data declaration error: {}", e))?;
    }

    let product = module.finish();
    let mut buffer = Vec::new();
    product.object.emit(&mut buffer).map_err(|e| format!("Object emission error: {}", e))?;
    Ok(buffer)
}

/// Emits a call to a host-provided interpreter builtin directly in native
/// code, so the compiled binary behaves like the reference machine instead of
/// lowering to the trivial monomorphized body that just returns 0.
///
/// - `print_int(value)` -> imports libc `putchar` and converts `value` to
///   signed decimal digits in generated code (sign, digits, newline), writes
///   them to stdout, returns `value`.
/// - `input_len()` -> the constant number of embedded source bytes.
/// - `input_byte(index)` -> loads the byte at `index` from the embedded source
///   bytes (0 when out of bounds), matching `Interpreter` semantics exactly.
/// - `read_file_len(path)` -> opens the file at `path` via libc `fopen`,
///   seeks to end and reports its length via `ftell`; returns `-1` if the
///   file cannot be opened. The path is passed as an Omni `String` (a
///   `(ptr, len)` aggregate) and is copied into a null-terminated buffer
///   before being handed to `fopen`.
/// - `read_file_byte(path, index)` -> opens the file at `path`, seeks to
///   `index`, reads one byte via `fgetc`, and returns it (or `0` if the file
///   cannot be opened or the byte is EOF).
///
/// On every path the result (or default) is stored into `destination` when
/// present, then control continues at `target` (handled by the caller).
#[allow(clippy::empty_line_after_doc_comments)]
/// Result of resolving a `read_file` path argument to a native pointer.
struct PathResolution {
    /// Pointer to a null-terminated path string.
    path_ptr: cranelift_codegen::ir::Value,
    /// Whether the buffer was malloc'd and must be freed after use.
    needs_free: bool,
}

/// Resolves the `read_file` path argument to a pointer to a null-terminated
/// C string. Handles both String locals (stack-resident aggregates copied
/// into a malloc'd buffer) and string-literal constants (embedded in the
/// object file as null-terminated data).
fn resolve_path_pointer(
    builder: &mut FunctionBuilder,
    module: &mut ObjectModule,
    emitter: &mut PlaceEmitter<'_, '_>,
    builtins: &mut BuiltinState,
    path: &omni_mir::ir::Operand,
    malloc_ref: cranelift_module::FuncId,
    func_name: &str,
) -> Result<PathResolution, String> {
    match path {
        omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::Lit(
            omni_mir::ast::Lit::String(path_str),
        )) => {
            let data_id = builtins.ensure_path_data(module, path_str)?;
            let name_ref = builder.func.declare_imported_user_function(UserExternalName {
                namespace: 1,
                index: data_id.as_u32(),
            });
            let gv = builder.func.create_global_value(GlobalValueData::Symbol {
                name: ExternalName::user(name_ref),
                offset: Imm64::new(0),
                colocated: true,
                tls: false,
            });
            Ok(PathResolution {
                path_ptr: builder.ins().symbol_value(types::I64, gv),
                needs_free: false,
            })
        }
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => {
            let path_place = place.clone();
            if !path_place.is_local() {
                return Err(format!(
                    "Codegen error: read_file path must be a local place in '{func_name}'"
                ));
            }
            let path_ty = emitter.body.local_decls[path_place.local].ty.ok_or_else(|| {
                format!("Codegen error: read_file path has no type in '{func_name}'")
            })?;
            if !matches!(emitter.tcx.get(path_ty), omni_mir::TyKind::String) {
                return Err(format!(
                    "Codegen error: read_file path must be String in '{func_name}'"
                ));
            }
            let (addr, _) = resolve_place_address(builder, emitter, &path_place, "read_file path")?;
            let (slot, base_offset) = match addr {
                NativeAddress::Stack { slot, offset } => (slot, offset),
                NativeAddress::Pointer(_) => {
                    return Err("Codegen error: read_file path must be stack-resident".into())
                }
            };
            let ptr_val =
                builder.ins().stack_load(types::I64, slot, stack_offset(base_offset, func_name)?);
            let len_offset = base_offset
                .checked_add(u64::from(types::I64.bytes()))
                .ok_or_else(|| "Codegen error: read_file String length overflow".to_string())?;
            let len_val =
                builder.ins().stack_load(types::I64, slot, stack_offset(len_offset, func_name)?);
            // buf = malloc(len + 1); copy path bytes one at a time; buf[len] = 0
            let one = builder.ins().iconst(types::I64, 1);
            let alloc_size = builder.ins().iadd(len_val, one);
            let malloc_func = module.declare_func_in_func(malloc_ref, builder.func);
            let malloc_inst = builder.ins().call(malloc_func, &[alloc_size]);
            let buf_ptr = builder.inst_results(malloc_inst)[0];

            // Copy loop over path[0..len); `i` is loop-carried via a block parameter.
            let copy_done = builder.create_block();
            let copy_loop = builder.create_block();
            builder.append_block_param(copy_loop, types::I64);
            let zero_i64 = builder.ins().iconst(types::I64, 0);
            builder.ins().jump(copy_loop, &[zero_i64]);

            builder.switch_to_block(copy_loop);
            let i = builder.block_params(copy_loop)[0];
            let in_range = builder.ins().icmp(IntCC::SignedLessThan, i, len_val);
            let copy_body = builder.create_block();
            builder.ins().brif(in_range, copy_body, &[], copy_done, &[]);

            builder.switch_to_block(copy_body);
            let src_addr = builder.ins().iadd(ptr_val, i);
            let byte = builder.ins().load(types::I8, MemFlags::trusted(), src_addr, 0);
            let dst_addr = builder.ins().iadd(buf_ptr, i);
            builder.ins().store(MemFlags::trusted(), byte, dst_addr, 0);
            let next_i = builder.ins().iadd(i, one);
            builder.ins().jump(copy_loop, &[next_i]);

            builder.switch_to_block(copy_done);
            let null_addr = builder.ins().iadd(buf_ptr, len_val);
            let zero_byte = builder.ins().iconst(types::I8, 0);
            builder.ins().store(MemFlags::trusted(), zero_byte, null_addr, 0);
            Ok(PathResolution { path_ptr: buf_ptr, needs_free: true })
        }
        _ => Err("Codegen error: read_file path must be a place or string literal".into()),
    }
}

/// Declares the libc functions needed by `read_file_len` / `read_file_byte`.
fn declare_file_libc_funcs(module: &mut ObjectModule) -> Result<FileLibcFuncs, String> {
    let ptr_ty = types::I64;
    let int_ty = types::I32;
    let default_cc = module.isa().default_call_conv();

    let make_sig = move |params: &[cranelift_codegen::ir::Type],
                         ret: cranelift_codegen::ir::Type| {
        let mut sig = Signature::new(default_cc);
        for p in params {
            sig.params.push(AbiParam::new(*p));
        }
        sig.returns.push(AbiParam::new(ret));
        sig
    };

    let malloc_ref = module
        .declare_function("malloc", Linkage::Import, &make_sig(&[ptr_ty], ptr_ty))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;
    let fopen_ref = module
        .declare_function("fopen", Linkage::Import, &make_sig(&[ptr_ty, ptr_ty], ptr_ty))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;
    let fclose_ref = module
        .declare_function("fclose", Linkage::Import, &make_sig(&[ptr_ty], int_ty))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;
    let fseek_ref = module
        .declare_function("fseek", Linkage::Import, &make_sig(&[ptr_ty, ptr_ty, int_ty], int_ty))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;
    let ftell_ref = module
        .declare_function("ftell", Linkage::Import, &make_sig(&[ptr_ty], ptr_ty))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;
    let fgetc_ref = module
        .declare_function("fgetc", Linkage::Import, &make_sig(&[ptr_ty], int_ty))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;
    let free_ref = module
        .declare_function("free", Linkage::Import, &make_sig(&[ptr_ty], types::I64))
        .map_err(|e| format!("Builtin declaration error: {e}"))?;

    Ok(FileLibcFuncs {
        malloc: malloc_ref,
        fopen: fopen_ref,
        fclose: fclose_ref,
        fseek: fseek_ref,
        ftell: ftell_ref,
        fgetc: fgetc_ref,
        free: free_ref,
    })
}

/// Libc function references for file I/O builtins.
struct FileLibcFuncs {
    malloc: cranelift_module::FuncId,
    fopen: cranelift_module::FuncId,
    fclose: cranelift_module::FuncId,
    fseek: cranelift_module::FuncId,
    ftell: cranelift_module::FuncId,
    fgetc: cranelift_module::FuncId,
    free: cranelift_module::FuncId,
}

/// Mode of file read operation.
enum ReadFileOp {
    Len,
    Byte,
}

/// Emits `read_file_len(path: String) -> Int` or `read_file_byte(path: String, index: Int) -> Int`
/// natively via libc file I/O. Handles both String-local paths (copied into a
/// malloc'd buffer) and string-literal paths (embedded in the object file).
fn emit_read_file_builtin(
    builder: &mut FunctionBuilder,
    module: &mut ObjectModule,
    emitter: &mut PlaceEmitter<'_, '_>,
    builtins: &mut BuiltinState,
    args: &[omni_mir::ir::Operand],
    destination: Option<omni_mir::ir::Place>,
    op: ReadFileOp,
) -> Result<(), String> {
    let path = match &op {
        ReadFileOp::Len => {
            let [path] = args else {
                return Err("Codegen error: read_file_len requires exactly 1 argument".into());
            };
            path
        }
        ReadFileOp::Byte => {
            let [path, _index] = args else {
                return Err("Codegen error: read_file_byte requires exactly 2 arguments".into());
            };
            path
        }
    };

    let index_val = match &op {
        ReadFileOp::Len => None,
        ReadFileOp::Byte => {
            let [_path, index] = args else {
                unreachable!("argument count checked above");
            };
            Some(lower_operand_to_cl(
                builder,
                emitter,
                module,
                &std::collections::HashMap::new(),
                index,
            )?)
        }
    };

    // Destination variable (scalar Int local).
    let dest_var = match &destination {
        Some(dest) if dest.is_local() => match emitter.storage.get(&dest.local) {
            Some(NativeStorage::Scalar(v)) => *v,
            _ => return Err("Codegen error: read_file destination has no scalar storage".into()),
        },
        Some(_) => {
            return Err("Codegen error: read_file destination must be a whole scalar local".into())
        }
        None => return Err("Codegen error: read_file requires a destination".into()),
    };

    // ---- Declare libc functions ----
    let funcs = declare_file_libc_funcs(module)?;
    let ptr_ty = types::I64;
    let int_ty = types::I32;

    // Resolve path to a native pointer.
    let path_res = resolve_path_pointer(
        builder,
        module,
        emitter,
        builtins,
        path,
        funcs.malloc,
        emitter.func_name,
    )?;

    // Mode string "r\0".
    let mode_data = builtins.ensure_mode_string(module)?;
    let mode_name_ref = builder.func.declare_imported_user_function(UserExternalName {
        namespace: 1,
        index: mode_data.as_u32(),
    });
    let mode_gv = builder.func.create_global_value(GlobalValueData::Symbol {
        name: ExternalName::user(mode_name_ref),
        offset: Imm64::new(0),
        colocated: true,
        tls: false,
    });
    let mode_ptr = builder.ins().symbol_value(ptr_ty, mode_gv);

    // file = fopen(path_ptr, "r")
    let fopen_func = module.declare_func_in_func(funcs.fopen, builder.func);
    let fopen_inst = builder.ins().call(fopen_func, &[path_res.path_ptr, mode_ptr]);
    let file_ptr = builder.inst_results(fopen_inst)[0];

    // Temporary variable for the result across basic blocks.
    // Both ops produce an `Int` (I64) result; the byte op zero-extends below.
    let result_ty = ptr_ty;
    // done_block merges the two results via a block parameter (SSA phi).
    let done_block = builder.create_block();
    builder.append_block_param(done_block, result_ty);

    // Basic blocks for the fopen NULL check.
    let null_block = builder.create_block();
    let success_block = builder.create_block();

    let is_null = builder.ins().icmp_imm(IntCC::Equal, file_ptr, 0);
    builder.ins().brif(is_null, null_block, &[], success_block, &[]);

    // null_block: if needs_free, free(path buffer); result = default.
    builder.switch_to_block(null_block);
    if path_res.needs_free {
        let free_func = module.declare_func_in_func(funcs.free, builder.func);
        let _ = builder.ins().call(free_func, &[path_res.path_ptr]);
    }
    let default_val = match op {
        ReadFileOp::Len => builder.ins().iconst(ptr_ty, -1),
        ReadFileOp::Byte => builder.ins().iconst(ptr_ty, 0),
    };
    builder.ins().jump(done_block, &[default_val]);

    // success_block: file-specific operation.
    builder.switch_to_block(success_block);
    let result = match op {
        ReadFileOp::Len => {
            // fseek(file, 0, SEEK_END); result = ftell(file)
            let zero_i64 = builder.ins().iconst(ptr_ty, 0);
            let seek_end = builder.ins().iconst(int_ty, 2); // SEEK_END
            let fseek_func = module.declare_func_in_func(funcs.fseek, builder.func);
            let _ = builder.ins().call(fseek_func, &[file_ptr, zero_i64, seek_end]);
            let ftell_func = module.declare_func_in_func(funcs.ftell, builder.func);
            let ftell_inst = builder.ins().call(ftell_func, &[file_ptr]);
            builder.inst_results(ftell_inst)[0]
        }
        ReadFileOp::Byte => {
            // fseek(file, index, SEEK_SET); byte = fgetc(file);
            // result = (byte == -1) ? 0 : byte
            let seek_set = builder.ins().iconst(int_ty, 0); // SEEK_SET
            let index_val = index_val.expect("index required for read_file_byte");
            let fseek_func = module.declare_func_in_func(funcs.fseek, builder.func);
            let _ = builder.ins().call(fseek_func, &[file_ptr, index_val, seek_set]);
            let fgetc_func = module.declare_func_in_func(funcs.fgetc, builder.func);
            let fgetc_inst = builder.ins().call(fgetc_func, &[file_ptr]);
            let byte_int = builder.inst_results(fgetc_inst)[0];
            let is_eof = builder.ins().icmp_imm(IntCC::Equal, byte_int, -1);
            let eof_zero = builder.ins().iconst(int_ty, 0);
            let selected = builder.ins().select(is_eof, eof_zero, byte_int);
            builder.ins().uextend(types::I64, selected)
        }
    };
    let fclose_func = module.declare_func_in_func(funcs.fclose, builder.func);
    let _ = builder.ins().call(fclose_func, &[file_ptr]);
    if path_res.needs_free {
        let free_func = module.declare_func_in_func(funcs.free, builder.func);
        let _ = builder.ins().call(free_func, &[path_res.path_ptr]);
    }
    builder.ins().jump(done_block, &[result]);

    // done_block: result arrives via block parameter.
    builder.switch_to_block(done_block);
    let result = builder.block_params(done_block)[0];

    builder.def_var(dest_var, result);
    Ok(())
}

/// Emits `read_file_len(path: String) -> Int` natively via libc file I/O.
fn emit_read_file_len(
    builder: &mut FunctionBuilder,
    module: &mut ObjectModule,
    emitter: &mut PlaceEmitter<'_, '_>,
    builtins: &mut BuiltinState,
    args: &[omni_mir::ir::Operand],
    destination: Option<omni_mir::ir::Place>,
) -> Result<(), String> {
    emit_read_file_builtin(builder, module, emitter, builtins, args, destination, ReadFileOp::Len)
}

/// Emits `read_file_byte(path: String, index: Int) -> Int` natively via libc
/// file I/O.
fn emit_read_file_byte(
    builder: &mut FunctionBuilder,
    module: &mut ObjectModule,
    emitter: &mut PlaceEmitter<'_, '_>,
    builtins: &mut BuiltinState,
    args: &[omni_mir::ir::Operand],
    destination: Option<omni_mir::ir::Place>,
) -> Result<(), String> {
    emit_read_file_builtin(builder, module, emitter, builtins, args, destination, ReadFileOp::Byte)
}

/// Emits a call to a host-provided interpreter builtin directly in native
/// code, so the compiled binary behaves like the reference machine instead of
/// lowering to the trivial monomorphized body that just returns 0.
fn emit_builtin_call(
    builder: &mut FunctionBuilder,
    module: &mut ObjectModule,
    emitter: &mut PlaceEmitter<'_, '_>,
    builtins: &mut BuiltinState,
    fn_name: &str,
    args: &[omni_mir::ir::Operand],
    destination: Option<omni_mir::ir::Place>,
) -> Result<(), String> {
    let result = match fn_name {
        BUILTIN_PRINT_INT => {
            let [value] = args else {
                return Err("Codegen error: print_int requires exactly 1 argument".into());
            };
            let value = lower_operand_to_cl(
                builder,
                emitter,
                module,
                &std::collections::HashMap::new(),
                value,
            )?;
            // Lazily declare libc `putchar` on first use. `putchar(int) -> int`
            // is a fixed-argument C function (not variadic), so its argument
            // passing convention is identical on every platform including
            // Apple ARM64 where variadic `printf` passes arguments on the
            // stack.
            let putchar_func = builtins.ensure_putchar(module)?;
            let putchar_ref = module.declare_func_in_func(putchar_func, builder.func);

            // Stack slots: 20-byte digit buffer, digit count (i64), magnitude (i64).
            let digit_buffer_slot = builder.create_sized_stack_slot(StackSlotData {
                kind: StackSlotKind::ExplicitSlot,
                size: 20,
                align_shift: 0,
            });
            let digit_count_slot = builder.create_sized_stack_slot(StackSlotData {
                kind: StackSlotKind::ExplicitSlot,
                size: 8,
                align_shift: 3,
            });
            let magnitude_slot = builder.create_sized_stack_slot(StackSlotData {
                kind: StackSlotKind::ExplicitSlot,
                size: 8,
                align_shift: 3,
            });

            let zero = builder.ins().iconst(types::I64, 0);
            let one = builder.ins().iconst(types::I64, 1);
            let ten = builder.ins().iconst(types::I64, 10);
            let minus_char = builder.ins().iconst(types::I32, 45); // '-'
            let zero_char = builder.ins().iconst(types::I32, 48); // '0'
            let newline_char = builder.ins().iconst(types::I32, 10); // '\n'

            // is_negative = value < 0 (signed comparison).
            let is_negative = builder.ins().icmp(IntCC::SignedLessThan, value, zero);

            // magnitude = if is_negative { -value } else { value }.
            // For i64::MIN, negation wraps to MIN, which as u64 is the correct
            // magnitude (0x8000_0000_0000_0000 = 9223372036854775808).
            let neg_value = builder.ins().isub(zero, value);
            let magnitude = builder.ins().select(is_negative, neg_value, value);

            // Store magnitude and initialise digit_count = 0.
            builder.ins().stack_store(magnitude, magnitude_slot, 0);
            builder.ins().stack_store(zero, digit_count_slot, 0);

            // Base address of the digit buffer (computed before the loop so it
            // dominates all exit blocks).
            let buf_addr = builder.ins().stack_addr(emitter.pointer_type, digit_buffer_slot, 0);

            // ---- Digit extraction loop: while magnitude != 0 ----
            let extract_done = builder.create_block();
            let extract_loop = builder.create_block();
            builder.append_block_param(extract_loop, types::I64);
            let extract_body = builder.create_block();

            let initial_mag = builder.ins().stack_load(types::I64, magnitude_slot, 0);
            builder.ins().jump(extract_loop, &[initial_mag]);

            builder.switch_to_block(extract_loop);
            let mag = builder.block_params(extract_loop)[0];
            let mag_is_zero = builder.ins().icmp(IntCC::Equal, mag, zero);
            builder.ins().brif(mag_is_zero, extract_done, &[], extract_body, &[]);

            builder.switch_to_block(extract_body);
            // digit = magnitude % 10 (unsigned).
            let digit = builder.ins().urem(mag, ten);
            // digit_char = digit + '0' (as i8). digit is I64; narrow to I32 with
            // ireduce (uextend would be the wrong direction, I64 -> I32).
            let digit_i32 = builder.ins().ireduce(types::I32, digit);
            let digit_char = builder.ins().iadd(digit_i32, zero_char);
            let digit_byte = builder.ins().ireduce(types::I8, digit_char);
            // Store at buffer[digit_count].
            let count = builder.ins().stack_load(types::I64, digit_count_slot, 0);
            let elem_addr = builder.ins().iadd(buf_addr, count);
            builder.ins().store(MemFlags::trusted(), digit_byte, elem_addr, 0);
            // digit_count += 1.
            let new_count = builder.ins().iadd(count, one);
            builder.ins().stack_store(new_count, digit_count_slot, 0);
            // magnitude = magnitude / 10 (unsigned).
            let new_mag = builder.ins().udiv(mag, ten);
            builder.ins().stack_store(new_mag, magnitude_slot, 0);
            builder.ins().jump(extract_loop, &[new_mag]);

            builder.switch_to_block(extract_done);

            // ---- If negative, emit '-' ----
            let skip_minus = builder.create_block();
            let emit_minus = builder.create_block();
            builder.ins().brif(is_negative, emit_minus, &[], skip_minus, &[]);

            builder.switch_to_block(emit_minus);
            builder.ins().call(putchar_ref, &[minus_char]);
            builder.ins().jump(skip_minus, &[]);

            builder.switch_to_block(skip_minus);

            // ---- If digit_count == 0, emit '0' (value was zero). ----
            let count_val = builder.ins().stack_load(types::I64, digit_count_slot, 0);
            let count_is_zero = builder.ins().icmp(IntCC::Equal, count_val, zero);
            let emit_zero_digit = builder.create_block();
            let emit_reverse_init = builder.create_block();
            let emit_reverse_loop = builder.create_block();
            builder.append_block_param(emit_reverse_loop, types::I64);
            let emit_newline = builder.create_block();
            builder.ins().brif(count_is_zero, emit_zero_digit, &[], emit_reverse_init, &[]);

            builder.switch_to_block(emit_zero_digit);
            builder.ins().call(putchar_ref, &[zero_char]);
            builder.ins().jump(emit_newline, &[]);

            builder.switch_to_block(emit_reverse_init);
            let start_counter = builder.ins().isub(count_val, one);
            builder.ins().jump(emit_reverse_loop, &[start_counter]);

            builder.switch_to_block(emit_reverse_loop);
            let counter = builder.block_params(emit_reverse_loop)[0];
            let counter_neg = builder.ins().icmp(IntCC::SignedLessThan, counter, zero);
            let emit_loop_body = builder.create_block();
            builder.ins().brif(counter_neg, emit_newline, &[], emit_loop_body, &[]);

            builder.switch_to_block(emit_loop_body);
            // char = buffer[counter].
            let char_addr = builder.ins().iadd(buf_addr, counter);
            let char_val = builder.ins().load(types::I8, MemFlags::trusted(), char_addr, 0);
            let char_val_ext = builder.ins().uextend(types::I32, char_val);
            builder.ins().call(putchar_ref, &[char_val_ext]);
            // counter -= 1.
            let next_counter = builder.ins().isub(counter, one);
            builder.ins().jump(emit_reverse_loop, &[next_counter]);

            builder.switch_to_block(emit_newline);

            // ---- putchar('\n') ----
            builder.ins().call(putchar_ref, &[newline_char]);

            // `print_int` returns `value`.
            value
        }
        BUILTIN_INPUT_LEN => builder.ins().iconst(types::I64, builtins.source_len as i64),
        BUILTIN_INPUT_BYTE => {
            let [index] = args else {
                return Err("Codegen error: input_byte requires exactly 1 argument".into());
            };
            let index_val = lower_operand_to_cl(
                builder,
                emitter,
                module,
                &std::collections::HashMap::new(),
                index,
            )?;
            if let Some(data_id) = builtins.source_data {
                let source_name_ref =
                    builder.func.declare_imported_user_function(UserExternalName {
                        namespace: 1,
                        index: data_id.as_u32(),
                    });
                let gv = builder.func.create_global_value(GlobalValueData::Symbol {
                    name: ExternalName::user(source_name_ref),
                    offset: Imm64::new(0),
                    colocated: true,
                    tls: false,
                });
                let base_ptr = builder.ins().symbol_value(types::I64, gv);
                let addr = builder.ins().iadd(base_ptr, index_val);
                // Bounds check matching the interpreter: 0 <= index < source_len,
                // otherwise return 0 without trapping.
                let len_val = builder.ins().iconst(types::I64, builtins.source_len as i64);
                let in_bounds = builder.ins().icmp(IntCC::SignedLessThan, index_val, len_val);
                let non_negative =
                    builder.ins().icmp_imm(IntCC::SignedGreaterThanOrEqual, index_val, 0);
                let valid = builder.ins().band(in_bounds, non_negative);
                let byte = builder.ins().load(types::I8, MemFlags::trusted(), addr, 0);
                let byte_ext = builder.ins().uextend(types::I64, byte);
                let zero = builder.ins().iconst(types::I64, 0);
                builder.ins().select(valid, byte_ext, zero)
            } else {
                builder.ins().iconst(types::I64, 0)
            }
        }
        BUILTIN_INPUT_I64 => {
            let [index] = args else {
                return Err("Codegen error: input_i64 requires exactly 1 argument".into());
            };
            let index_val = lower_operand_to_cl(
                builder,
                emitter,
                module,
                &std::collections::HashMap::new(),
                index,
            )?;
            if let Some(data_id) = builtins.source_data {
                let source_name_ref =
                    builder.func.declare_imported_user_function(UserExternalName {
                        namespace: 1,
                        index: data_id.as_u32(),
                    });
                let gv = builder.func.create_global_value(GlobalValueData::Symbol {
                    name: ExternalName::user(source_name_ref),
                    offset: Imm64::new(0),
                    colocated: true,
                    tls: false,
                });
                let base_ptr = builder.ins().symbol_value(types::I64, gv);
                let addr = builder.ins().iadd(base_ptr, index_val);
                // Bounds check matching the interpreter: 0 <= index and
                // index + 8 <= source_len, otherwise return 0 without trapping.
                let len_val = builder.ins().iconst(types::I64, builtins.source_len as i64);
                let in_bounds = builder.ins().icmp(IntCC::SignedLessThan, index_val, len_val);
                let non_negative =
                    builder.ins().icmp_imm(IntCC::SignedGreaterThanOrEqual, index_val, 0);
                let enough_room = builder.ins().icmp_imm(
                    IntCC::SignedLessThanOrEqual,
                    index_val,
                    builtins.source_len as i64 - 8,
                );
                let inner = builder.ins().band(in_bounds, non_negative);
                let valid = builder.ins().band(inner, enough_room);
                // Load 8 bytes little-endian as a single i64.
                let word = builder.ins().load(types::I64, MemFlags::trusted(), addr, 0);
                let zero = builder.ins().iconst(types::I64, 0);
                builder.ins().select(valid, word, zero)
            } else {
                builder.ins().iconst(types::I64, 0)
            }
        }
        BUILTIN_READ_FILE_LEN => {
            return emit_read_file_len(builder, module, emitter, builtins, args, destination);
        }
        BUILTIN_READ_FILE_BYTE => {
            return emit_read_file_byte(builder, module, emitter, builtins, args, destination);
        }
        _ => {
            return Err(format!("Codegen error: unknown builtin '{fn_name}'"));
        }
    };

    if let Some(dest) = destination {
        if dest.is_local() {
            let variable = match emitter.storage.get(&dest.local) {
                Some(NativeStorage::Scalar(variable)) => *variable,
                _ => {
                    return Err(format!(
                        "Codegen error: builtin '{fn_name}' destination {:?} has no scalar native storage",
                        dest
                    ));
                }
            };
            builder.def_var(variable, result);
        } else {
            return Err(format!(
                "Codegen error: builtin '{fn_name}' destination must be a whole scalar local"
            ));
        }
    }
    Ok(())
}

/// Per-function lowering context for Stage 4C place resolution.
///
/// `tcx` is the program context the MIR was verified against (read-only).
/// `layout_workspace` is a clone used whenever computing a projected type
/// needs to intern substituted struct field types. `layout` is the
/// [`TargetLayout`] authority for every offset; nothing here invents one.
struct PlaceEmitter<'a, 'l> {
    tcx: &'a omni_mir::TyCtxt,
    layout_workspace: &'a mut omni_mir::TyCtxt,
    struct_defs: &'a HashMap<String, omni_mir::ast::StructDef>,
    layout: &'a TargetLayout<'l>,
    storage: &'a HashMap<omni_mir::ir::Local, NativeStorage>,
    body: &'a omni_mir::ir::Body,
    func_name: &'a str,
    pointer_type: cranelift_codegen::ir::Type,
}

/// Emits `place = rvalue`, honouring the Stage 4C storage split.
///
/// A whole scalar local keeps the historical `def_var` path. A whole
/// aggregate local is initialized element-wise from an aggregate rvalue or
/// copied from another aggregate. A projected place is a scalar store through
/// the layout-derived address; storing an aggregate value through a projection
/// is rejected because a projection names one scalar sublocation.
fn emit_assign(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    module: &mut ObjectModule,
    place: &omni_mir::ir::Place,
    rval: &omni_mir::ir::Rvalue,
    function_abis: &std::collections::HashMap<String, NativeFunctionAbi>,
) -> Result<(), String> {
    let storage = emitter.storage.get(&place.local).cloned().ok_or_else(|| {
        format!(
            "Codegen error: assignment target local {:?} in '{}' has no native representation",
            place.local, emitter.func_name
        )
    })?;
    match storage {
        NativeStorage::Scalar(variable) => {
            if !place.is_local() {
                return Err(format!(
                    "Codegen error: assignment to {} in '{}' projects into scalar local {:?}, which has no sublocations",
                    place, emitter.func_name, place.local
                ));
            }
            let val = lower_rvalue_to_cl(builder, emitter, module, function_abis, rval)?;
            builder.def_var(variable, val);
            Ok(())
        }
        NativeStorage::Aggregate { slot, layout } => {
            if place.is_local() {
                let ty = emitter.body.local_decls[place.local].ty.ok_or_else(|| {
                    format!(
                        "Codegen error: aggregate local {:?} in '{}' has no type",
                        place.local, emitter.func_name
                    )
                })?;
                let site = AggregateSite { slot, offset: 0, ty, layout };
                emit_aggregate_store(
                    builder,
                    emitter,
                    module,
                    function_abis,
                    &site,
                    rval,
                    &format!("initialization of aggregate local {:?}", place.local),
                )
            } else {
                let (address, _) =
                    resolve_place_address(builder, emitter, place, "assignment target")?;
                let val = lower_rvalue_to_cl(builder, emitter, module, function_abis, rval)?;
                match address {
                    NativeAddress::Stack { slot, offset } => {
                        builder.ins().stack_store(
                            val,
                            slot,
                            stack_offset(offset, emitter.func_name)?,
                        );
                    }
                    NativeAddress::Pointer(ptr) => {
                        builder.ins().store(cranelift_codegen::ir::MemFlags::new(), val, ptr, 0);
                    }
                }
                Ok(())
            }
        }
    }
}

/// One end of an aggregate move: where it lives plus what it is.
///
/// Bundling the slot, offset, MIR type and layout keeps the copy and store
/// helpers honest about what travels together instead of threading four
/// parallel arguments. The layout is owned (a small clone) so a site never
/// borrows the lowering context it is passed alongside.
#[derive(Debug, Clone)]
struct AggregateSite {
    slot: StackSlot,
    offset: u64,
    ty: omni_mir::Ty,
    layout: TypeLayout,
}

impl AggregateSite {
    /// Derives the child site for one layout part.
    fn child(
        &self,
        part_ty: omni_mir::Ty,
        part: &PartLayout,
        context: &str,
    ) -> Result<Self, String> {
        let offset = self
            .offset
            .checked_add(part.offset)
            .ok_or_else(|| format!("Codegen error: {} overflows its aggregate offset", context))?;
        Ok(Self { slot: self.slot, offset, ty: part_ty, layout: part.layout.clone() })
    }
}

/// Converts a layout byte offset into a Cranelift stack offset.
///
/// Stack slots in Stage 4C are small compiler-managed locals, so an offset
/// that does not fit is a symptom of a corrupt layout, not a large object.
fn stack_offset(offset: u64, func_name: &str) -> Result<i32, String> {
    i32::try_from(offset).map_err(|_| {
        format!(
            "Codegen error: aggregate offset {} in '{}' exceeds the stack-offset range",
            offset, func_name
        )
    })
}

/// Resolves a place rooted at an aggregate local to its stack slot, byte
/// offset and final layout by walking the projection chain.
///
/// `Field` covers struct fields by name and tuple positions by numeric name;
/// `ConstantIndex` covers constant tuple/array positions. A runtime `Index`
/// is rejected: address arithmetic alone would skip the bounds check, which
/// is the Stage 4D milestone. `Deref` is rejected: references have no
/// aggregate storage yet.
fn aggregate_place_address(
    storage: &HashMap<omni_mir::ir::Local, NativeStorage>,
    place: &omni_mir::ir::Place,
    context: &str,
) -> Result<(StackSlot, u64, TypeLayout), String> {
    let (slot, mut layout) = match storage.get(&place.local) {
        Some(NativeStorage::Aggregate { slot, layout }) => (*slot, layout.clone()),
        _ => {
            return Err(format!(
                "Codegen error: {} {} is not rooted at an aggregate local",
                context, place
            ));
        }
    };
    let mut offset = 0u64;
    for projection in &place.projections {
        let part = match projection {
            omni_mir::ir::Projection::Field(name) => layout
                .parts
                .iter()
                .find(|p| p.name.as_deref() == Some(name.as_str()))
                .or_else(|| name.parse::<usize>().ok().and_then(|i| layout.parts.get(i)))
                .ok_or_else(|| {
                    format!("Codegen error: {} {} has no field '{}'", context, place, name)
                })?,
            omni_mir::ir::Projection::ConstantIndex(index) => {
                layout.parts.get(*index).ok_or_else(|| {
                    format!(
                        "Codegen error: {} {} indexes out of bounds at position {}",
                        context, place, index
                    )
                })?
            }
            omni_mir::ir::Projection::Index(_) => {
                return Err(format!(
                    "Codegen error: {} {} uses a runtime index, which requires runtime bounds checks (Stage 4D); only constant indices are natively addressable",
                    context, place
                ));
            }
            omni_mir::ir::Projection::Deref => {
                return Err(format!(
                    "Codegen error: {} {} dereferences a reference, which has no aggregate storage",
                    context, place
                ));
            }
        };
        offset = offset.checked_add(part.offset).ok_or_else(|| {
            format!("Codegen error: {} {} overflows its aggregate offset", context, place)
        })?;
        layout = part.layout.clone();
    }
    Ok((slot, offset, layout))
}

/// Resolves the MIR type of one struct field after generic substitution.
///
/// This mirrors the lowering-time authority: the declaration supplies the
/// field's `TypeSpec`, the concrete type arguments supply the substitution.
fn struct_field_ty(
    emitter: &mut PlaceEmitter,
    struct_ty: omni_mir::Ty,
    field: &str,
) -> Result<omni_mir::Ty, String> {
    match emitter.tcx.get(struct_ty).clone() {
        omni_mir::TyKind::Struct(name, args) => {
            let def = emitter.struct_defs.get(&name).cloned().ok_or_else(|| {
                format!("Codegen error: unknown struct '{}' in '{}'", name, emitter.func_name)
            })?;
            let mut env = omni_mir::SubstEnv::new();
            for (param, arg) in def.type_params.iter().zip(args.iter()) {
                env.insert(param.clone(), *arg);
            }
            let spec =
                def.fields.iter().find(|f| f.name == field).map(|f| f.ty.clone()).ok_or_else(
                    || {
                        format!(
                            "Codegen error: struct '{}' in '{}' has no field '{}'",
                            name, emitter.func_name, field
                        )
                    },
                )?;
            Ok(emitter.layout_workspace.lower_type_spec(&spec, &env))
        }
        other => Err(format!(
            "Codegen error: field projection in '{}' requires a struct, found {:?}",
            emitter.func_name, other
        )),
    }
}

/// Resolves the type of a projected place by walking the chain from the root
/// local's type. Same authority as MIR lowering, so a projection cannot be
/// typed one way when read and another way when written.
fn projected_ty(
    emitter: &mut PlaceEmitter,
    base_ty: omni_mir::Ty,
    projections: &[omni_mir::ir::Projection],
) -> Result<omni_mir::Ty, String> {
    let mut current = base_ty;
    for projection in projections {
        current = match projection {
            omni_mir::ir::Projection::Field(name) => match emitter.tcx.get(current).clone() {
                omni_mir::TyKind::Struct(..) => struct_field_ty(emitter, current, name)?,
                omni_mir::TyKind::Tuple(elements) => {
                    let index: usize = name.parse().map_err(|_| {
                        format!(
                            "Codegen error: tuple field '{}' in '{}' is not a numeric index",
                            name, emitter.func_name
                        )
                    })?;
                    *elements.get(index).ok_or_else(|| {
                        format!(
                            "Codegen error: tuple field index {} in '{}' is out of bounds",
                            index, emitter.func_name
                        )
                    })?
                }
                other => {
                    return Err(format!(
                        "Codegen error: field projection in '{}' requires a struct or tuple, found {:?}",
                        emitter.func_name, other
                    ));
                }
            },
            omni_mir::ir::Projection::ConstantIndex(index) => {
                match emitter.tcx.get(current).clone() {
                    omni_mir::TyKind::Array(element, length) => {
                        if *index >= length {
                            return Err(format!(
                                "Codegen error: array index {} in '{}' is out of bounds for length {}",
                                index, emitter.func_name, length
                            ));
                        }
                        element
                    }
                    omni_mir::TyKind::Tuple(elements) => {
                        *elements.get(*index).ok_or_else(|| {
                            format!(
                                "Codegen error: tuple index {} in '{}' is out of bounds",
                                index, emitter.func_name
                            )
                        })?
                    }
                    other => {
                        return Err(format!(
                            "Codegen error: constant index projection in '{}' requires an array or tuple, found {:?}",
                            emitter.func_name, other
                        ));
                    }
                }
            }
            // The element type is statically known; the address walk still
            // rejects the access itself until Stage 4D bounds checks exist.
            omni_mir::ir::Projection::Index(_) => match emitter.tcx.get(current).clone() {
                omni_mir::TyKind::Array(element, _) => element,
                other => {
                    return Err(format!(
                        "Codegen error: index projection in '{}' requires an array, found {:?}",
                        emitter.func_name, other
                    ));
                }
            },
            omni_mir::ir::Projection::Deref => match emitter.tcx.get(current).clone() {
                omni_mir::TyKind::Reference { inner, .. } => inner,
                other => {
                    return Err(format!(
                        "Codegen error: deref projection in '{}' requires a reference, found {:?}",
                        emitter.func_name, other
                    ));
                }
            },
        };
    }
    Ok(current)
}

/// Lists the `(name, type)` parts of an aggregate type in layout order.
///
/// Tuple and array parts are positional; struct parts follow declaration
/// order with generic substitution applied, matching [`TargetLayout`].
fn aggregate_part_tys(
    emitter: &mut PlaceEmitter,
    aggregate_ty: omni_mir::Ty,
) -> Result<Vec<(Option<String>, omni_mir::Ty)>, String> {
    match emitter.tcx.get(aggregate_ty).clone() {
        omni_mir::TyKind::Tuple(elements) => {
            Ok(elements.into_iter().map(|element| (None, element)).collect())
        }
        omni_mir::TyKind::Array(element, length) => Ok(vec![(None, element); length]),
        omni_mir::TyKind::Struct(name, args) => {
            let def = emitter.struct_defs.get(&name).cloned().ok_or_else(|| {
                format!("Codegen error: unknown struct '{}' in '{}'", name, emitter.func_name)
            })?;
            let mut env = omni_mir::SubstEnv::new();
            for (param, arg) in def.type_params.iter().zip(args.iter()) {
                env.insert(param.clone(), *arg);
            }
            let mut lowered = Vec::with_capacity(def.fields.len());
            for f in &def.fields {
                lowered.push((
                    Some(f.name.clone()),
                    emitter.layout_workspace.lower_type_spec(&f.ty, &env),
                ));
            }
            Ok(lowered)
        }
        other => Err(format!(
            "Codegen error: aggregate part types in '{}' require a tuple, array or struct, found {:?}",
            emitter.func_name, other
        )),
    }
}

#[derive(Debug, Clone, Copy)]
enum NativeAddress {
    Stack { slot: StackSlot, offset: u64 },
    Pointer(cranelift_codegen::ir::Value),
}

/// Resolves an aggregate-rooted place to either a stack-slot offset or a
/// computed pointer. Static field/constant projections remain stack-relative;
/// the first dynamic array projection switches to pointer arithmetic and all
/// following projections extend that pointer. The MIR verifier guarantees that
/// every dynamic index reaches this code only after its corresponding
/// BoundsCheck.
fn resolve_place_address(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    place: &omni_mir::ir::Place,
    context: &str,
) -> Result<(NativeAddress, TypeLayout), String> {
    let (slot, root_layout) = match emitter.storage.get(&place.local) {
        Some(NativeStorage::Aggregate { slot, layout }) => (*slot, layout.clone()),
        _ => {
            return Err(format!(
                "Codegen error: {} {} is not rooted at an aggregate local",
                context, place
            ));
        }
    };
    let root_ty = emitter.body.local_decls[place.local].ty.ok_or_else(|| {
        format!("Codegen error: local {:?} in '{}' has no type", place.local, emitter.func_name)
    })?;

    let mut current_ty = root_ty;
    let mut layout = root_layout;
    let mut static_offset = 0u64;
    let mut pointer = None;

    for (projection_index, projection) in place.projections.iter().enumerate() {
        let part = match projection {
            omni_mir::ir::Projection::Field(name) => layout
                .parts
                .iter()
                .find(|p| p.name.as_deref() == Some(name.as_str()))
                .or_else(|| name.parse::<usize>().ok().and_then(|i| layout.parts.get(i)))
                .ok_or_else(|| {
                    format!("Codegen error: {} {} has no field '{}'", context, place, name)
                })?
                .clone(),
            omni_mir::ir::Projection::ConstantIndex(index) => {
                layout.parts.get(*index).cloned().ok_or_else(|| {
                    format!(
                        "Codegen error: {} {} indexes out of bounds at position {}",
                        context, place, index
                    )
                })?
            }
            omni_mir::ir::Projection::Index(index_local) => {
                let array_len = match emitter.tcx.get(current_ty).clone() {
                    omni_mir::TyKind::Array(_, length) => length,
                    other => {
                        return Err(format!(
                            "Codegen error: {} dynamic index requires an array, found {:?}",
                            context, other
                        ));
                    }
                };
                if layout.parts.len() != array_len {
                    return Err(format!(
                        "Codegen error: {} array layout has {} parts for length {}",
                        context,
                        layout.parts.len(),
                        array_len
                    ));
                }
                let stride = match array_len {
                    0 => 0,
                    1 => layout.size,
                    _ => layout.parts[1].offset.checked_sub(layout.parts[0].offset).ok_or_else(
                        || {
                            format!(
                                "Codegen error: {} array element offsets are not monotonic",
                                context
                            )
                        },
                    )?,
                };

                let index_value = match emitter.storage.get(index_local) {
                    Some(NativeStorage::Scalar(variable)) => builder.use_var(*variable),
                    _ => {
                        return Err(format!(
                            "Codegen error: {} dynamic index local {:?} has no scalar storage",
                            context, index_local
                        ));
                    }
                };
                let index_pointer = if emitter.pointer_type == cranelift_codegen::ir::types::I64 {
                    index_value
                } else if emitter.pointer_type == cranelift_codegen::ir::types::I32 {
                    builder.ins().ireduce(cranelift_codegen::ir::types::I32, index_value)
                } else {
                    return Err(format!(
                        "Codegen error: {} target pointer type {:?} is unsupported for array addressing",
                        context, emitter.pointer_type
                    ));
                };
                let stride_value = builder.ins().iconst(
                    emitter.pointer_type,
                    i64::try_from(stride).map_err(|_| {
                        format!(
                            "Codegen error: {} array stride {} exceeds pointer immediate range",
                            context, stride
                        )
                    })?,
                );
                let byte_offset = builder.ins().imul(index_pointer, stride_value);

                let base_pointer = match pointer {
                    Some(ptr) => ptr,
                    None => builder.ins().stack_addr(
                        emitter.pointer_type,
                        slot,
                        stack_offset(static_offset, emitter.func_name)?,
                    ),
                };
                let ptr = builder.ins().iadd(base_pointer, byte_offset);
                pointer = Some(ptr);
                static_offset = 0;
                let prefix_end = projection_index + 1;
                current_ty = projected_ty(emitter, root_ty, &place.projections[..prefix_end])?;
                if projection_index + 1 < place.projections.len() {
                    layout = emitter
                        .layout
                        .aggregate_layout(emitter.layout_workspace, current_ty)
                        .map_err(|e| {
                            format!(
                                "Codegen error: {} cannot lay out dynamic array element: {}",
                                context, e
                            )
                        })?;
                }
                continue;
            }
            omni_mir::ir::Projection::Deref => {
                return Err(format!(
                    "Codegen error: {} {} dereferences a reference, which has no aggregate storage",
                    context, place
                ));
            }
        };

        static_offset = static_offset.checked_add(part.offset).ok_or_else(|| {
            format!("Codegen error: {} {} overflows its aggregate offset", context, place)
        })?;
        if let Some(ptr) = pointer {
            let delta = builder.ins().iconst(
                emitter.pointer_type,
                i64::try_from(part.offset).map_err(|_| {
                    format!(
                        "Codegen error: {} projection offset {} exceeds pointer immediate range",
                        context, part.offset
                    )
                })?,
            );
            pointer = Some(builder.ins().iadd(ptr, delta));
        }
        let prefix_end = projection_index + 1;
        current_ty = projected_ty(emitter, root_ty, &place.projections[..prefix_end])?;
        layout = part.layout;
    }

    let final_layout = layout;
    let address = match pointer {
        Some(ptr) => NativeAddress::Pointer(ptr),
        None => NativeAddress::Stack { slot, offset: static_offset },
    };
    Ok((address, final_layout))
}

/// Loads a scalar value out of a projected place: address from the layout
/// walk, Cranelift type from the projected MIR type.
/// Loads a scalar value out of a projected place: address from the layout
/// walk, Cranelift type from the projected MIR type.
fn emit_projected_place_load(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    place: &omni_mir::ir::Place,
) -> Result<cranelift_codegen::ir::Value, String> {
    let context = format!("read of {}", place);
    let root_ty = emitter.body.local_decls[place.local].ty.ok_or_else(|| {
        format!("Codegen error: local {:?} in '{}' has no type", place.local, emitter.func_name)
    })?;
    let ty = projected_ty(emitter, root_ty, &place.projections)?;
    let clif_ty = emitter.layout.scalar_clif_type(emitter.tcx, ty).ok_or_else(|| {
        format!(
            "Codegen error: {} in '{}' is aggregate-typed and has no scalar SSA form; copy it into an aggregate destination instead",
            context, emitter.func_name
        )
    })?;
    let (address, _) = resolve_place_address(builder, emitter, place, &context)?;
    Ok(match address {
        NativeAddress::Stack { slot, offset } => {
            builder.ins().stack_load(clif_ty, slot, stack_offset(offset, emitter.func_name)?)
        }
        NativeAddress::Pointer(ptr) => {
            builder.ins().load(clif_ty, cranelift_codegen::ir::MemFlags::new(), ptr, 0)
        }
    })
}

/// Resolves an operand that must denote a whole or projected aggregate to its
/// storage triple plus MIR type and layout. Scalar-typed projections are
/// refused: they belong in scalar destinations, not aggregate copies.
fn resolve_aggregate_operand(
    emitter: &mut PlaceEmitter,
    operand: &omni_mir::ir::Operand,
    context: &str,
) -> Result<AggregateSite, String> {
    let place = match operand {
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => place.clone(),
        omni_mir::ir::Operand::Constant(_) => {
            return Err(format!(
                "Codegen error: {} requires an aggregate place, found a constant",
                context
            ));
        }
    };
    if place.is_local() {
        match emitter.storage.get(&place.local).cloned() {
            Some(NativeStorage::Aggregate { slot, layout }) => {
                let ty = emitter.body.local_decls[place.local].ty.ok_or_else(|| {
                    format!(
                        "Codegen error: aggregate local {:?} in '{}' has no type",
                        place.local, emitter.func_name
                    )
                })?;
                Ok(AggregateSite { slot, offset: 0, ty, layout })
            }
            _ => Err(format!(
                "Codegen error: {} requires an aggregate local, found {:?} in '{}'",
                context, place.local, emitter.func_name
            )),
        }
    } else {
        let (slot, offset, layout) = aggregate_place_address(emitter.storage, &place, context)?;
        let root_ty = emitter.body.local_decls[place.local].ty.ok_or_else(|| {
            format!("Codegen error: local {:?} in '{}' has no type", place.local, emitter.func_name)
        })?;
        let ty = projected_ty(emitter, root_ty, &place.projections)?;
        if emitter.layout.scalar_clif_type(emitter.tcx, ty).is_some() {
            return Err(format!(
                "Codegen error: {} reads scalar-typed {}; use a scalar destination instead",
                context, place
            ));
        }
        Ok(AggregateSite { slot, offset, ty, layout })
    }
}

/// Resolves an `Rvalue::Field`/`Rvalue::Index` that yields a whole aggregate
/// (for example a nested-struct read) to its storage triple.
fn resolve_projection_source(
    emitter: &mut PlaceEmitter,
    base: &omni_mir::ir::Operand,
    projection: omni_mir::ir::Projection,
    ty: omni_mir::Ty,
    context: &str,
) -> Result<AggregateSite, String> {
    let base_place = match base {
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => place.clone(),
        omni_mir::ir::Operand::Constant(_) => {
            return Err(format!(
                "Codegen error: {} base must be a place, found a constant",
                context
            ));
        }
    };
    let mut full = base_place;
    full.projections.push(projection);
    let root_ty = emitter.body.local_decls[full.local].ty.ok_or_else(|| {
        format!("Codegen error: local {:?} in '{}' has no type", full.local, emitter.func_name)
    })?;
    let recomputed = projected_ty(emitter, root_ty, &full.projections)?;
    if recomputed != ty {
        return Err(format!(
            "Codegen error: {} in '{}' declares type {:?} but the projection resolves to {:?}",
            context,
            emitter.func_name,
            emitter.tcx.get(ty),
            emitter.tcx.get(recomputed)
        ));
    }
    let (slot, offset, layout) = aggregate_place_address(emitter.storage, &full, context)?;
    Ok(AggregateSite { slot, offset, ty, layout })
}

/// Copies an aggregate from an incoming pointer into callee-owned stack
/// storage. TargetLayout remains the only authority for member offsets.
fn copy_aggregate_from_pointer(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    dst: &AggregateSite,
    src_ptr: cranelift_codegen::ir::Value,
    context: &str,
) -> Result<(), String> {
    fn visit(
        builder: &mut FunctionBuilder,
        emitter: &mut PlaceEmitter,
        dst: &AggregateSite,
        src_ptr: cranelift_codegen::ir::Value,
        src_offset: u64,
        context: &str,
    ) -> Result<(), String> {
        if let Some(clif_ty) = emitter.layout.scalar_clif_type(emitter.tcx, dst.ty) {
            if dst.layout.size != u64::from(clif_ty.bytes()) {
                return Err(format!(
                    "Codegen error: {} scalar layout size {} disagrees with {:?}",
                    context, dst.layout.size, dst.ty
                ));
            }
            let value = builder.ins().load(
                clif_ty,
                cranelift_codegen::ir::MemFlags::new(),
                src_ptr,
                stack_offset(src_offset, emitter.func_name)?,
            );
            builder.ins().stack_store(
                value,
                dst.slot,
                stack_offset(dst.offset, emitter.func_name)?,
            );
            return Ok(());
        }

        let part_tys = aggregate_part_tys(emitter, dst.ty)?;
        if part_tys.len() != dst.layout.parts.len() {
            return Err(format!(
                "Codegen error: {} aggregate type and layout disagree on part count",
                context
            ));
        }
        for (index, ((name, part_ty), part)) in
            part_tys.into_iter().zip(dst.layout.parts.iter()).enumerate()
        {
            if part.name != name {
                return Err(format!(
                    "Codegen error: {} part {} names {:?} but the layout names {:?}",
                    context, index, name, part.name
                ));
            }
            let next_src_offset = src_offset.checked_add(part.offset).ok_or_else(|| {
                format!("Codegen error: {} overflows its source pointer offset", context)
            })?;
            visit(
                builder,
                emitter,
                &dst.child(part_ty, part, context)?,
                src_ptr,
                next_src_offset,
                context,
            )?;
        }
        Ok(())
    }

    visit(builder, emitter, dst, src_ptr, 0, context)
}

/// Copies a callee-owned aggregate into caller-provided result storage.
fn copy_aggregate_to_pointer(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    src: &AggregateSite,
    dst_ptr: cranelift_codegen::ir::Value,
    context: &str,
) -> Result<(), String> {
    fn visit(
        builder: &mut FunctionBuilder,
        emitter: &mut PlaceEmitter,
        src: &AggregateSite,
        dst_ptr: cranelift_codegen::ir::Value,
        dst_offset: u64,
        context: &str,
    ) -> Result<(), String> {
        if let Some(clif_ty) = emitter.layout.scalar_clif_type(emitter.tcx, src.ty) {
            if src.layout.size != u64::from(clif_ty.bytes()) {
                return Err(format!(
                    "Codegen error: {} scalar layout size {} disagrees with {:?}",
                    context, src.layout.size, src.ty
                ));
            }
            let value = builder.ins().stack_load(
                clif_ty,
                src.slot,
                stack_offset(src.offset, emitter.func_name)?,
            );
            builder.ins().store(
                cranelift_codegen::ir::MemFlags::new(),
                value,
                dst_ptr,
                stack_offset(dst_offset, emitter.func_name)?,
            );
            return Ok(());
        }

        let part_tys = aggregate_part_tys(emitter, src.ty)?;
        if part_tys.len() != src.layout.parts.len() {
            return Err(format!(
                "Codegen error: {} aggregate type and layout disagree on part count",
                context
            ));
        }
        for (index, ((name, part_ty), part)) in
            part_tys.into_iter().zip(src.layout.parts.iter()).enumerate()
        {
            if part.name != name {
                return Err(format!(
                    "Codegen error: {} part {} names {:?} but the layout names {:?}",
                    context, index, name, part.name
                ));
            }
            let next_dst_offset = dst_offset.checked_add(part.offset).ok_or_else(|| {
                format!("Codegen error: {} overflows its result pointer offset", context)
            })?;
            visit(
                builder,
                emitter,
                &src.child(part_ty, part, context)?,
                dst_ptr,
                next_dst_offset,
                context,
            )?;
        }
        Ok(())
    }

    visit(builder, emitter, src, dst_ptr, 0, context)
}

/// Copies one aggregate value onto another, recursing through nested
/// aggregates. Both sides share one concrete type, so their layouts must be
/// identical; scalar leaves move through ordinary SSA loads and stores.
fn copy_aggregate(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    dst: &AggregateSite,
    src: &AggregateSite,
    context: &str,
) -> Result<(), String> {
    if dst.ty != src.ty {
        return Err(format!(
            "Codegen error: {} copies {:?} into {:?}, which have different types",
            context,
            emitter.tcx.get(src.ty),
            emitter.tcx.get(dst.ty)
        ));
    }
    if dst.layout != src.layout {
        return Err(format!("Codegen error: {} source and destination layouts disagree", context));
    }
    match emitter.tcx.get(dst.ty).clone() {
        omni_mir::TyKind::Int
        | omni_mir::TyKind::Bool
        | omni_mir::TyKind::Byte
        | omni_mir::TyKind::Char
        | omni_mir::TyKind::Float => {
            let clif_ty =
                emitter.layout.scalar_clif_type(emitter.tcx, dst.ty).ok_or_else(|| {
                    format!("Codegen error: {} has no scalar representation", context)
                })?;
            let value = builder.ins().stack_load(
                clif_ty,
                src.slot,
                stack_offset(src.offset, emitter.func_name)?,
            );
            builder.ins().stack_store(
                value,
                dst.slot,
                stack_offset(dst.offset, emitter.func_name)?,
            );
            Ok(())
        }
        omni_mir::TyKind::Tuple(_) | omni_mir::TyKind::Array(..) | omni_mir::TyKind::Struct(..) => {
            let part_tys = aggregate_part_tys(emitter, dst.ty)?;
            if part_tys.len() != dst.layout.parts.len() {
                return Err(format!(
                    "Codegen error: {} type and layout disagree on part count",
                    context
                ));
            }
            for (index, ((name, part_ty), part)) in
                part_tys.into_iter().zip(dst.layout.parts.iter()).enumerate()
            {
                if part.name != name {
                    return Err(format!(
                        "Codegen error: {} part {} names {:?} but the layout names {:?}",
                        context, index, name, part.name
                    ));
                }
                copy_aggregate(
                    builder,
                    emitter,
                    &dst.child(part_ty, part, context)?,
                    &src.child(part_ty, part, context)?,
                    context,
                )?;
            }
            Ok(())
        }
        other => {
            Err(format!("Codegen error: {} cannot copy unrepresentable type {:?}", context, other))
        }
    }
}

/// Stores one constructor operand into a single aggregate part.
///
/// Scalar parts lower the operand to an SSA value, gated against the part's
/// MIR type so an `I64` can never silently land in an `F64` field. Nested
/// aggregate parts recurse through [`copy_aggregate`]. Zero-sized parts
/// (empty aggregates) occupy nothing and store nothing.
fn emit_part_store(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    module: &mut ObjectModule,
    function_abis: &std::collections::HashMap<String, NativeFunctionAbi>,
    site: &AggregateSite,
    operand: &omni_mir::ir::Operand,
    context: &str,
) -> Result<(), String> {
    if site.layout.size == 0 && site.layout.parts.is_empty() {
        return Ok(());
    }
    if let Some(clif_ty) = emitter.layout.scalar_clif_type(emitter.tcx, site.ty) {
        if site.layout.size != u64::from(clif_ty.bytes()) {
            return Err(format!(
                "Codegen error: {} part layout size {} disagrees with its {:?} type",
                context,
                site.layout.size,
                emitter.tcx.get(site.ty)
            ));
        }
        let value = lower_operand_to_cl(builder, emitter, module, function_abis, operand)?;
        if builder.func.dfg.value_type(value) != clif_ty {
            return Err(format!(
                "Codegen error: {} part expects {:?} but the operand lowers to {:?}",
                context,
                clif_ty,
                builder.func.dfg.value_type(value)
            ));
        }
        builder.ins().stack_store(value, site.slot, stack_offset(site.offset, emitter.func_name)?);
        Ok(())
    } else {
        match emitter.tcx.get(site.ty) {
            omni_mir::TyKind::Tuple(_)
            | omni_mir::TyKind::Array(..)
            | omni_mir::TyKind::Struct(..) => {}
            other => {
                return Err(format!(
                    "Codegen error: {} cannot store unrepresentable part type {:?}",
                    context, other
                ));
            }
        }
        let src = resolve_aggregate_operand(emitter, operand, context)?;
        copy_aggregate(builder, emitter, site, &src, context)
    }
}

/// Reads the constant position out of an index operand.
///
/// Only literal subscripts are natively addressable. A computed subscript
/// needs the Stage 4D bounds-check path, so it is rejected with that reason
/// rather than being emitted as an unchecked access.
fn constant_index_position(
    index: &omni_mir::ir::Operand,
    func_name: &str,
) -> Result<usize, String> {
    match index {
        omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::Lit(omni_mir::ast::Lit::Int(n)))
            if *n >= 0 =>
        {
            Ok(*n as usize)
        }
        _ => Err(format!(
            "Codegen error: dynamic array indexing in '{}' requires runtime bounds checks (Stage 4D); only constant indices are natively addressable",
            func_name
        )),
    }
}

/// Loads a scalar out of an `Rvalue::Field`/`Rvalue::Index`.
///
/// The MIR-declared result type is cross-checked against the recomputed
/// projection type, and must be scalar: an aggregate-typed projection read
/// belongs to [`emit_aggregate_store`], not to SSA value lowering.
fn emit_projection_load(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    base: &omni_mir::ir::Operand,
    projection: omni_mir::ir::Projection,
    ty: omni_mir::Ty,
    context: &str,
) -> Result<cranelift_codegen::ir::Value, String> {
    let base_place = match base {
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => place.clone(),
        omni_mir::ir::Operand::Constant(_) => {
            return Err(format!(
                "Codegen error: {} base must be a place, found a constant",
                context
            ));
        }
    };
    let mut full = base_place;
    full.projections.push(projection);
    let root_ty = emitter.body.local_decls[full.local].ty.ok_or_else(|| {
        format!("Codegen error: local {:?} in '{}' has no type", full.local, emitter.func_name)
    })?;
    let projected = projected_ty(emitter, root_ty, &full.projections)?;
    if projected != ty {
        return Err(format!(
            "Codegen error: {} in '{}' declares type {:?} but projection resolves to {:?}",
            context,
            emitter.func_name,
            emitter.tcx.get(ty),
            emitter.tcx.get(projected)
        ));
    }
    let clif_ty = emitter.layout.scalar_clif_type(emitter.tcx, ty).ok_or_else(|| {
        format!(
            "Codegen error: {} in '{}' is aggregate-typed and has no scalar SSA form; store it into an aggregate destination instead",
            context, emitter.func_name
        )
    })?;
    let (address, _) = resolve_place_address(builder, emitter, &full, context)?;
    Ok(match address {
        NativeAddress::Stack { slot, offset } => {
            builder.ins().stack_load(clif_ty, slot, stack_offset(offset, emitter.func_name)?)
        }
        NativeAddress::Pointer(ptr) => {
            builder.ins().load(clif_ty, cranelift_codegen::ir::MemFlags::new(), ptr, 0)
        }
    })
}

fn emit_index_projection_load(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    base: &omni_mir::ir::Operand,
    projection_operand: &omni_mir::ir::Operand,
    ty: omni_mir::Ty,
    context: &str,
) -> Result<cranelift_codegen::ir::Value, String> {
    let base_place = match base {
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => place.clone(),
        omni_mir::ir::Operand::Constant(_) => {
            return Err(format!(
                "Codegen error: {} base must be a place, found a constant",
                context
            ));
        }
    };
    let projection = match projection_operand {
        omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::Lit(omni_mir::ast::Lit::Int(
            n,
        ))) if *n >= 0 => omni_mir::ir::Projection::ConstantIndex(*n as usize),
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => {
            omni_mir::ir::Projection::Index(place.local)
        }
        _ => {
            return Err(format!(
                "Codegen error: {} has an unsupported dynamic index operand",
                context
            ));
        }
    };
    let mut full = base_place;
    full.projections.push(projection);
    let root_ty = emitter.body.local_decls[full.local].ty.ok_or_else(|| {
        format!("Codegen error: local {:?} in '{}' has no type", full.local, emitter.func_name)
    })?;
    let projected = projected_ty(emitter, root_ty, &full.projections)?;
    if projected != ty {
        return Err(format!(
            "Codegen error: {} in '{}' declares type {:?} but projection resolves to {:?}",
            context,
            emitter.func_name,
            emitter.tcx.get(ty),
            emitter.tcx.get(projected)
        ));
    }
    let clif_ty = emitter.layout.scalar_clif_type(emitter.tcx, ty).ok_or_else(|| {
        format!(
            "Codegen error: {} in '{}' is aggregate-typed and has no scalar SSA form; store it into an aggregate destination instead",
            context, emitter.func_name
        )
    })?;
    let (address, _) = resolve_place_address(builder, emitter, &full, context)?;
    Ok(match address {
        NativeAddress::Stack { slot, offset } => {
            builder.ins().stack_load(clif_ty, slot, stack_offset(offset, emitter.func_name)?)
        }
        NativeAddress::Pointer(ptr) => {
            builder.ins().load(clif_ty, cranelift_codegen::ir::MemFlags::new(), ptr, 0)
        }
    })
}

/// Stores an rvalue into a whole aggregate destination.
///
/// Constructors write each part through [`emit_part_store`], which recurses
/// into nested aggregates. Whole-aggregate reads (`Use` of an aggregate
/// place, or an aggregate-typed `Field`/`Index` such as a nested-struct
/// read) copy through [`copy_aggregate`]. Scalar rvalues are rejected: they
/// belong in scalar destinations.
fn emit_aggregate_store(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    module: &mut ObjectModule,
    function_abis: &std::collections::HashMap<String, NativeFunctionAbi>,
    site: &AggregateSite,
    rval: &omni_mir::ir::Rvalue,
    context: &str,
) -> Result<(), String> {
    match rval {
        omni_mir::ir::Rvalue::Struct { name, fields, ty } => {
            if *ty != site.ty {
                return Err(format!(
                    "Codegen error: {} declares {:?} but the destination is {:?}",
                    context,
                    emitter.tcx.get(*ty),
                    emitter.tcx.get(site.ty)
                ));
            }
            match emitter.tcx.get(site.ty).clone() {
                omni_mir::TyKind::Struct(def_name, _) if def_name == *name => {}
                other => {
                    return Err(format!(
                        "Codegen error: {} constructs struct '{}' into {:?}",
                        context, name, other
                    ));
                }
            }
            let part_tys = aggregate_part_tys(emitter, site.ty)?;
            if fields.len() != site.layout.parts.len() || fields.len() != part_tys.len() {
                return Err(format!(
                    "Codegen error: {} constructs struct '{}' with {} fields but the layout has {}",
                    context,
                    name,
                    fields.len(),
                    site.layout.parts.len()
                ));
            }
            for (field_name, operand) in fields {
                let index = part_tys
                    .iter()
                    .position(|(part_name, _)| part_name.as_deref() == Some(field_name.as_str()))
                    .ok_or_else(|| {
                        format!(
                            "Codegen error: {} constructs unknown field '{}.{}'",
                            context, name, field_name
                        )
                    })?;
                let part = &site.layout.parts[index];
                emit_part_store(
                    builder,
                    emitter,
                    module,
                    function_abis,
                    &site.child(part_tys[index].1, part, context)?,
                    operand,
                    &format!("{} field '{}.{}'", context, name, field_name),
                )?;
            }
            Ok(())
        }
        omni_mir::ir::Rvalue::Aggregate { kind, operands, ty } => {
            if *ty != site.ty {
                return Err(format!(
                    "Codegen error: {} declares {:?} but the destination is {:?}",
                    context,
                    emitter.tcx.get(*ty),
                    emitter.tcx.get(site.ty)
                ));
            }
            let part_tys = match kind {
                omni_mir::ir::AggregateKind::Tuple => match emitter.tcx.get(site.ty).clone() {
                    omni_mir::TyKind::Tuple(elements) => elements
                        .into_iter()
                        .map(|element| (None::<String>, element))
                        .collect::<Vec<_>>(),
                    other => {
                        return Err(format!(
                            "Codegen error: {} builds a tuple into {:?}",
                            context, other
                        ));
                    }
                },
                omni_mir::ir::AggregateKind::Array => match emitter.tcx.get(site.ty).clone() {
                    omni_mir::TyKind::Array(element, length) => {
                        if operands.len() != length {
                            return Err(format!(
                                "Codegen error: {} builds an array of {} elements into length {}",
                                context,
                                operands.len(),
                                length
                            ));
                        }
                        vec![(None, element); length]
                    }
                    other => {
                        return Err(format!(
                            "Codegen error: {} builds an array into {:?}",
                            context, other
                        ));
                    }
                },
            };
            if operands.len() != site.layout.parts.len() || operands.len() != part_tys.len() {
                return Err(format!(
                    "Codegen error: {} builds {} operands but the layout has {} parts",
                    context,
                    operands.len(),
                    site.layout.parts.len()
                ));
            }
            for (index, operand) in operands.iter().enumerate() {
                let part = &site.layout.parts[index];
                emit_part_store(
                    builder,
                    emitter,
                    module,
                    function_abis,
                    &site.child(part_tys[index].1, part, context)?,
                    operand,
                    &format!("{} part {}", context, index),
                )?;
            }
            Ok(())
        }
        omni_mir::ir::Rvalue::Use(operand) => {
            let src = resolve_aggregate_operand(emitter, operand, context)?;
            copy_aggregate(builder, emitter, site, &src, context)
        }
        omni_mir::ir::Rvalue::Field { base, field, ty } => {
            if *ty != site.ty {
                return Err(format!(
                    "Codegen error: {} declares {:?} but the destination is {:?}",
                    context,
                    emitter.tcx.get(*ty),
                    emitter.tcx.get(site.ty)
                ));
            }
            let src = resolve_projection_source(
                emitter,
                base,
                omni_mir::ir::Projection::Field(field.clone()),
                *ty,
                context,
            )?;
            copy_aggregate(builder, emitter, site, &src, context)
        }
        omni_mir::ir::Rvalue::Index { base, index, ty } => {
            if *ty != site.ty {
                return Err(format!(
                    "Codegen error: {} declares {:?} but the destination is {:?}",
                    context,
                    emitter.tcx.get(*ty),
                    emitter.tcx.get(site.ty)
                ));
            }
            let position = constant_index_position(index, emitter.func_name)?;
            let src = resolve_projection_source(
                emitter,
                base,
                omni_mir::ir::Projection::ConstantIndex(position),
                *ty,
                context,
            )?;
            copy_aggregate(builder, emitter, site, &src, context)
        }
        omni_mir::ir::Rvalue::EnumField { enum_name, variant, .. } => Err(format!(
            "Codegen error: aggregate enum payload '{}::{}' requires target tagged-layout metadata",
            enum_name, variant
        )),
        other => Err(format!(
            "Codegen error: {} cannot be initialized from scalar rvalue {:?}; aggregates initialize from constructors and aggregate copies",
            context, other
        )),
    }
}

fn lower_operand_to_cl(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    module: &mut ObjectModule,
    function_abis: &std::collections::HashMap<String, NativeFunctionAbi>,
    op: &omni_mir::ir::Operand,
) -> Result<cranelift_codegen::ir::Value, String> {
    match op {
        omni_mir::ir::Operand::Copy(place) | omni_mir::ir::Operand::Move(place) => {
            if place.is_local() {
                match emitter.storage.get(&place.local).cloned() {
                    Some(NativeStorage::Scalar(variable)) => Ok(builder.use_var(variable)),
                    Some(NativeStorage::Aggregate { .. }) => Err(format!(
                        "Codegen error: aggregate local {:?} in '{}' cannot be used as a scalar SSA value; copy it into an aggregate destination instead",
                        place.local, emitter.func_name
                    )),
                    None => Err(format!(
                        "Codegen error: unbound local {:?} in '{}'",
                        place.local, emitter.func_name
                    )),
                }
            } else {
                emit_projected_place_load(builder, emitter, place)
            }
        }
        omni_mir::ir::Operand::Constant(c) => match c {
            omni_mir::ir::Constant::FnRef(name) => {
                let callee_abi = function_abis.get(name).ok_or_else(|| {
                    format!("Codegen error: indirect call target '{}' not found", name)
                })?;
                let sig = signature_for_native_abi(module, callee_abi);
                let func_id = module
                    .declare_function(name, Linkage::Export, &sig)
                    .map_err(|e| format!("Codegen error: failed to declare '{}': {}", name, e))?;
                let func_ref = module.declare_func_in_func(func_id, builder.func);
                Ok(builder.ins().func_addr(emitter.pointer_type, func_ref))
            }
            omni_mir::ir::Constant::Lit(lit) => match lit {
                omni_mir::ast::Lit::Int(n) => Ok(builder.ins().iconst(types::I64, *n)),
                omni_mir::ast::Lit::Bool(b) => {
                    Ok(builder.ins().iconst(types::I64, if *b { 1 } else { 0 }))
                }
                omni_mir::ast::Lit::Byte(b) => Ok(builder.ins().iconst(types::I64, *b as i64)),
                omni_mir::ast::Lit::Char(c) => Ok(builder.ins().iconst(types::I64, *c as i64)),
                omni_mir::ast::Lit::Float(bits) => {
                    Ok(builder.ins().f64const(f64::from_bits(*bits)))
                }
                _ => Err(format!("Unsupported literal form in MIR codegen: {:?}", lit)),
            },
        },
    }
}
fn lower_rvalue_to_cl(
    builder: &mut FunctionBuilder,
    emitter: &mut PlaceEmitter,
    module: &mut ObjectModule,
    function_abis: &std::collections::HashMap<String, NativeFunctionAbi>,
    rval: &omni_mir::ir::Rvalue,
) -> Result<cranelift_codegen::ir::Value, String> {
    match rval {
        omni_mir::ir::Rvalue::Use(op) => lower_operand_to_cl(builder, emitter, module, function_abis, op),
        omni_mir::ir::Rvalue::BinaryOp(op, lhs, rhs) => {
            let l = lower_operand_to_cl(builder, emitter, module, function_abis, lhs)?;
            let r = lower_operand_to_cl(builder, emitter, module, function_abis, rhs)?;
            let is_float = builder.func.dfg.value_type(l) == types::F64;
            match op {
                omni_mir::ir::BinOp::Add if is_float => Ok(builder.ins().fadd(l, r)),
                omni_mir::ir::BinOp::Sub if is_float => Ok(builder.ins().fsub(l, r)),
                omni_mir::ir::BinOp::Mul if is_float => Ok(builder.ins().fmul(l, r)),
                omni_mir::ir::BinOp::Div if is_float => Ok(builder.ins().fdiv(l, r)),
                omni_mir::ir::BinOp::Add => Ok(builder.ins().iadd(l, r)),
                omni_mir::ir::BinOp::Sub => Ok(builder.ins().isub(l, r)),
                omni_mir::ir::BinOp::Mul => Ok(builder.ins().imul(l, r)),
                omni_mir::ir::BinOp::Div => Ok(builder.ins().sdiv(l, r)),
                omni_mir::ir::BinOp::Rem => Ok(builder.ins().srem(l, r)),
                omni_mir::ir::BinOp::Eq if is_float => lower_float_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::FloatCC::Equal,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Eq => lower_int_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::IntCC::Equal,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Ne if is_float => lower_float_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::FloatCC::NotEqual,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Ne => lower_int_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::IntCC::NotEqual,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Lt if is_float => lower_float_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::FloatCC::LessThan,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Lt => lower_int_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::IntCC::SignedLessThan,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Gt if is_float => lower_float_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::FloatCC::GreaterThan,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Gt => lower_int_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::IntCC::SignedGreaterThan,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Le if is_float => lower_float_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::FloatCC::LessThanOrEqual,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Le => lower_int_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::IntCC::SignedLessThanOrEqual,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Ge if is_float => lower_float_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::FloatCC::GreaterThanOrEqual,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::Ge => lower_int_comparison(
                    builder,
                    cranelift_codegen::ir::condcodes::IntCC::SignedGreaterThanOrEqual,
                    l,
                    r,
                ),
                omni_mir::ir::BinOp::BitAnd => Ok(builder.ins().band(l, r)),
                omni_mir::ir::BinOp::BitOr => Ok(builder.ins().bor(l, r)),
                omni_mir::ir::BinOp::BitXor => Ok(builder.ins().bxor(l, r)),
                omni_mir::ir::BinOp::Shl => Ok(builder.ins().ishl(l, r)),
                omni_mir::ir::BinOp::Shr => Ok(builder.ins().sshr(l, r)),
            }
        }
        omni_mir::ir::Rvalue::Aggregate { kind, .. } => Err(format!(
            "Codegen error: aggregate {:?} cannot initialize a scalar destination; store it into an aggregate local instead",
            kind
        )),
        omni_mir::ir::Rvalue::Field { base, field, ty } => emit_projection_load(
            builder,
            emitter,
            base,
            omni_mir::ir::Projection::Field(field.clone()),
            *ty,
            "field projection",
        ),
        omni_mir::ir::Rvalue::Struct { name, .. } => Err(format!(
            "Codegen error: struct constructor '{}' cannot initialize a scalar destination; store it into an aggregate local instead",
            name
        )),
        omni_mir::ir::Rvalue::EnumVariant { enum_name, variant, .. } => Err(format!(
            "Codegen error: enum constructor '{}::{}' requires target tagged-layout metadata",
            enum_name, variant
        )),
        omni_mir::ir::Rvalue::EnumField { enum_name, variant, .. } => Err(format!(
            "Codegen error: enum payload '{}::{}' requires target tagged-layout metadata",
            enum_name, variant
        )),
        omni_mir::ir::Rvalue::Reference { .. } => Err(
            "Codegen error: reference value representation requires target pointer/lifetime ABI".into(),
        ),
        omni_mir::ir::Rvalue::FnRef(name) => {
            let callee_abi = function_abis.get(name).ok_or_else(|| {
                format!("Codegen error: indirect call target '{}' not found", name)
            })?;
            let sig = signature_for_native_abi(module, callee_abi);
            let func_id = module
                .declare_function(name, Linkage::Export, &sig)
                .map_err(|e| format!("Codegen error: failed to declare '{}': {}", name, e))?;
            let func_ref = module.declare_func_in_func(func_id, builder.func);
            Ok(builder.ins().func_addr(emitter.pointer_type, func_ref))
        }
        omni_mir::ir::Rvalue::Range { .. } => Err(
            "Codegen error: range value representation requires target layout metadata".into(),
        ),
        omni_mir::ir::Rvalue::Index { base, index, ty } => emit_index_projection_load(
            builder,
            emitter,
            base,
            index,
            *ty,
            "index projection",
        ),
        omni_mir::ir::Rvalue::Cast { operand, from, to } => {
            let value = lower_operand_to_cl(builder, emitter, module, function_abis, operand)?;
            let from_float = matches!(emitter.tcx.get(*from), omni_mir::TyKind::Float);
            let to_float = matches!(emitter.tcx.get(*to), omni_mir::TyKind::Float);
            match (from_float, to_float) {
                (false, false) => Ok(value),
                (false, true) => Ok(builder.ins().fcvt_from_sint(types::F64, value)),
                (true, false) => Ok(builder.ins().fcvt_to_sint(types::I64, value)),
                (true, true) => Ok(value),
            }
        }
        omni_mir::ir::Rvalue::UnaryOp(op, operand) => {
            let val = lower_operand_to_cl(builder, emitter, module, function_abis, operand)?;
            match op {
                omni_mir::ir::UnOp::Neg => {
                    if builder.func.dfg.value_type(val) == types::F64 {
                        Ok(builder.ins().fneg(val))
                    } else {
                        Ok(builder.ins().ineg(val))
                    }
                }
                omni_mir::ir::UnOp::Not => {
                    let one = builder.ins().iconst(types::I64, 1);
                    Ok(builder.ins().bxor(val, one))
                }
                omni_mir::ir::UnOp::BitNot => {
                    let all_ones = builder.ins().iconst(types::I64, -1);
                    Ok(builder.ins().bxor(val, all_ones))
                }
            }
        }
    }
}

fn lower_float_comparison(
    builder: &mut FunctionBuilder,
    condition: cranelift_codegen::ir::condcodes::FloatCC,
    lhs: cranelift_codegen::ir::Value,
    rhs: cranelift_codegen::ir::Value,
) -> Result<cranelift_codegen::ir::Value, String> {
    let predicate = builder.ins().fcmp(condition, lhs, rhs);
    let one = builder.ins().iconst(types::I64, 1);
    let zero = builder.ins().iconst(types::I64, 0);
    Ok(builder.ins().select(predicate, one, zero))
}

fn lower_int_comparison(
    builder: &mut FunctionBuilder,
    condition: cranelift_codegen::ir::condcodes::IntCC,
    lhs: cranelift_codegen::ir::Value,
    rhs: cranelift_codegen::ir::Value,
) -> Result<cranelift_codegen::ir::Value, String> {
    let predicate = builder.ins().icmp(condition, lhs, rhs);
    let one = builder.ins().iconst(types::I64, 1);
    let zero = builder.ins().iconst(types::I64, 0);
    Ok(builder.ins().select(predicate, one, zero))
}

pub mod llvm_emit;

pub mod model;

pub mod backend;

pub mod layout;

pub use layout::{LayoutError, PartLayout, TargetFacts, TargetLayout, TypeLayout};

/// The rules deciding how Omni aggregates use target facts.
///
/// This is the *policy* half, and every rule here is an Omni decision that the
/// target does **not** make for us. They are written out so the resulting ABI is
/// reviewable rather than emergent:
///
/// 1. **Scalar size comes from the selected Cranelift type**, and scalar
///    alignment is that same size. Not from the Omni type's name and not from a
///    hard-coded table. This matters because codegen currently maps `Int`,
///    `Bool`, `Byte` and `Char` all to `I64`; a `Bool` occupying eight bytes is a
///    consequence of that mapping, not a target fact, and the layout layer must
///    not pretend otherwise.
/// 2. **Aggregate alignment is the strictest part alignment.** An aggregate is
///    at least as aligned as its most aligned part.
/// 3. **Each part starts at the next offset satisfying its own alignment**,
///    producing interior padding. This is the ordinary cost of honouring field
///    alignment and keeps every field addressable at its natural alignment.
/// 4. **Parts appear in declaration order.** Declaration order is the only
///    ordering the repository currently specifies; no reordering for padding
///    density is performed, because that would be an ABI choice the
///    specification has not made.
/// 5. **Aggregate size is rounded up to its own alignment**, so an array of the
///    aggregate repeats on a correct stride.
/// 6. **An empty aggregate is zero-sized and aligned to 1.** The grammar admits
///    zero-field structs, and stating that they occupy nothing is better than
///    fabricating a size for them.
///
/// These rules are policy, and changing any of them changes Omni's ABI. They
/// are recorded here as a single reviewable list precisely so that such a change
/// is a deliberate decision rather than a side effect.
pub const LAYOUT_POLICY_RULES: [&str; 6] = [
    "scalar size from the selected Cranelift type; scalar alignment equals its size",
    "aggregate alignment is the strictest part alignment",
    "each part starts at the next offset satisfying its own alignment",
    "parts appear in declaration order; no padding-density reordering",
    "aggregate size is rounded up to its own alignment",
    "an empty aggregate is zero-sized and aligned to 1",
];

#[cfg(test)]
mod tests {
    use super::*;
    use omni_mir::{ast, MonomorphizedProgram};

    #[test]
    fn test_cfg_join_uses_cranelift_variable_ssa() {
        use std::fs;
        use std::process::Command;
        use std::sync::atomic::{AtomicU64, Ordering};

        let source = ast::GenericFnDef {
            name: "omni_main".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Int,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Literal(ast::Lit::Int(0)),
        };
        let mut tcx = omni_mir::TyCtxt::new();
        let int = tcx.intern(omni_mir::TyKind::Int);

        let mut locals = index_vec::IndexVec::new();
        let ret = locals
            .push(omni_mir::ir::LocalDecl { name: Some("_return".to_string()), ty: Some(int) });

        let mut blocks = index_vec::IndexVec::new();
        blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::SwitchInt {
                discr: omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::Lit(ast::Lit::Int(
                    1,
                ))),
                targets: vec![(1, omni_mir::ir::BasicBlock::from_usize(1))],
                otherwise: omni_mir::ir::BasicBlock::from_usize(2),
            }),
        });
        blocks.push(omni_mir::ir::BlockData {
            statements: vec![omni_mir::ir::Statement::Assign(
                omni_mir::ir::Place::local(ret),
                omni_mir::ir::Rvalue::Use(omni_mir::ir::Operand::Constant(
                    omni_mir::ir::Constant::Lit(ast::Lit::Int(41)),
                )),
            )],
            terminator: Some(omni_mir::ir::Terminator::Goto(omni_mir::ir::BasicBlock::from_usize(
                3,
            ))),
        });
        blocks.push(omni_mir::ir::BlockData {
            statements: vec![omni_mir::ir::Statement::Assign(
                omni_mir::ir::Place::local(ret),
                omni_mir::ir::Rvalue::Use(omni_mir::ir::Operand::Constant(
                    omni_mir::ir::Constant::Lit(ast::Lit::Int(7)),
                )),
            )],
            terminator: Some(omni_mir::ir::Terminator::Goto(omni_mir::ir::BasicBlock::from_usize(
                3,
            ))),
        });
        blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });

        let mir = omni_mir::ir::MirProgram {
            tcx,
            functions: vec![omni_mir::ir::MirFunction {
                name: "omni_main".to_string(),
                params: vec![],
                return_place: ret,
                return_type: ast::TypeSpec::Int,
                body: omni_mir::ir::Body { blocks, local_decls: locals, ..Default::default() },
            }],
            struct_defs: std::collections::HashMap::new(),
            enum_defs: std::collections::HashMap::new(),
        };
        omni_verify::MirVerifier::verify_program(&mir).expect("hand-built CFG must verify");

        let source_program = omni_mir::MonomorphizedProgram { functions: vec![source] };
        let object = compile_mir_program(&source_program, &mir, &[]).expect("CFG native emission");

        static SEQ: AtomicU64 = AtomicU64::new(0);
        let stem = format!(
            "omni-codegen-cfg-e2e-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let dir = std::env::temp_dir();
        let object_path = dir.join(format!("{stem}.o"));
        let shim_path = dir.join(format!("{stem}_shim.rs"));
        let exe_path = dir.join(format!("{stem}.exe"));
        fs::write(&object_path, object).expect("object write");
        // Linked through `rustc` rather than `cc`: the toolchain running
        // these tests always ships its own linker driver, so end-to-end
        // execution does not depend on a separately installed C toolchain. A
        // two-line shim supplies the entry point and calls `omni_main`.
        fs::write(
            &shim_path,
            "unsafe extern \"C\" { fn omni_main() -> i64; }\nfn main() { std::process::exit(unsafe { omni_main() } as i32); }\n",
        )
        .expect("shim write");

        let link = Command::new("rustc")
            .arg("--edition=2021")
            .arg(&shim_path)
            .arg("-o")
            .arg(&exe_path)
            .arg("-C")
            .arg(format!("link-arg={}", object_path.display()))
            .output()
            .expect("rustc must be available");
        assert!(
            link.status.success(),
            "rustc link failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&link.stdout),
            String::from_utf8_lossy(&link.stderr)
        );

        let run = Command::new(&exe_path).status().expect("executable must run");
        assert_eq!(run.code(), Some(41));

        fs::remove_file(object_path).ok();
        fs::remove_file(shim_path).ok();
        fs::remove_file(exe_path).ok();
    }

    #[test]
    fn test_compile_mir_program_rejects_source_mir_semantic_type_mismatch() {
        let source = ast::GenericFnDef {
            name: "main".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Bool,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Literal(ast::Lit::Bool(true)),
        };
        let mut tcx = omni_mir::TyCtxt::new();
        let int = tcx.intern(omni_mir::TyKind::Int);

        let mut locals = index_vec::IndexVec::new();
        let ret = locals
            .push(omni_mir::ir::LocalDecl { name: Some("_return".to_string()), ty: Some(int) });
        let mut blocks = index_vec::IndexVec::new();
        blocks.push(omni_mir::ir::BlockData {
            statements: vec![omni_mir::ir::Statement::Assign(
                omni_mir::ir::Place::local(ret),
                omni_mir::ir::Rvalue::Use(omni_mir::ir::Operand::Constant(
                    omni_mir::ir::Constant::Lit(ast::Lit::Int(1)),
                )),
            )],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });

        let mir = omni_mir::ir::MirProgram {
            tcx,
            functions: vec![omni_mir::ir::MirFunction {
                name: "main".to_string(),
                params: vec![],
                return_place: ret,
                return_type: ast::TypeSpec::Int,
                body: omni_mir::ir::Body { blocks, local_decls: locals, ..Default::default() },
            }],
            struct_defs: std::collections::HashMap::new(),
            enum_defs: std::collections::HashMap::new(),
        };
        omni_verify::MirVerifier::verify_program(&mir)
            .expect("MIR fixture must be internally typed");

        let err = compile_mir_program(
            &omni_mir::MonomorphizedProgram { functions: vec![source] },
            &mir,
            &[],
        )
        .expect_err("source Bool and MIR Int must not share an ABI class");
        assert!(err.contains("source/MIR semantic type mismatch"));
    }

    #[test]
    fn test_compile_mir_program_rejects_cleanup_edge() {
        let touch = ast::GenericFnDef {
            name: "touch".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Unit,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Block(vec![]),
        };
        let main = ast::GenericFnDef {
            name: "main".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Unit,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Block(vec![]),
        };

        let mut tcx = omni_mir::TyCtxt::new();
        let unit = tcx.intern(omni_mir::TyKind::Unit);

        let mut touch_locals = index_vec::IndexVec::new();
        let touch_ret = touch_locals
            .push(omni_mir::ir::LocalDecl { name: Some("_return".to_string()), ty: Some(unit) });
        let mut touch_blocks = index_vec::IndexVec::new();
        touch_blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });

        let mut main_locals = index_vec::IndexVec::new();
        let main_ret = main_locals
            .push(omni_mir::ir::LocalDecl { name: Some("_return".to_string()), ty: Some(unit) });
        let mut main_blocks = index_vec::IndexVec::new();
        main_blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::Call {
                func: omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::FnRef(
                    "touch".to_string(),
                )),
                args: vec![],
                destination: None,
                target: omni_mir::ir::BasicBlock::from_usize(1),
                cleanup: Some(omni_mir::ir::BasicBlock::from_usize(2)),
            }),
        });
        main_blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });
        main_blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });

        let mir = omni_mir::ir::MirProgram {
            tcx,
            functions: vec![
                omni_mir::ir::MirFunction {
                    name: "touch".to_string(),
                    params: vec![],
                    return_place: touch_ret,
                    return_type: ast::TypeSpec::Unit,
                    body: omni_mir::ir::Body {
                        blocks: touch_blocks,
                        local_decls: touch_locals,
                        ..Default::default()
                    },
                },
                omni_mir::ir::MirFunction {
                    name: "main".to_string(),
                    params: vec![],
                    return_place: main_ret,
                    return_type: ast::TypeSpec::Unit,
                    body: omni_mir::ir::Body {
                        blocks: main_blocks,
                        local_decls: main_locals,
                        ..Default::default()
                    },
                },
            ],
            struct_defs: std::collections::HashMap::new(),
            enum_defs: std::collections::HashMap::new(),
        };

        let err =
            compile_mir_program(&MonomorphizedProgram { functions: vec![touch, main] }, &mir, &[])
                .expect_err("native backend must not erase a MIR cleanup edge");
        assert!(err.contains("unsupported cleanup/unwind edge"));
    }

    #[test]
    fn test_indirect_function_pointer_call_verifies_emits_and_executes() {
        use std::fs;
        use std::process::Command;
        use std::sync::atomic::{AtomicU64, Ordering};

        let callee_source = ast::GenericFnDef {
            name: "inc".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![("value".to_string(), ast::TypeSpec::Int)],
            return_type: ast::TypeSpec::Int,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Binary {
                op: ast::BinOp::Add,
                lhs: Box::new(ast::Expr::Var("value".to_string())),
                rhs: Box::new(ast::Expr::Literal(ast::Lit::Int(1))),
            },
        };
        let caller_source = ast::GenericFnDef {
            name: "omni_main".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Int,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Call {
                func: "inc".to_string(),
                generic_args: vec![],
                args: vec![ast::Expr::Literal(ast::Lit::Int(41))],
            },
        };

        let mut tcx = omni_mir::TyCtxt::new();
        let int = tcx.intern(omni_mir::TyKind::Int);
        let fn_ptr = tcx.intern(omni_mir::TyKind::FnPtr(vec![int], int));

        let mut callee_locals = index_vec::IndexVec::new();
        let callee_return = callee_locals
            .push(omni_mir::ir::LocalDecl { name: Some("_return".to_string()), ty: Some(int) });
        let callee_arg = callee_locals
            .push(omni_mir::ir::LocalDecl { name: Some("value".to_string()), ty: Some(int) });
        let mut callee_blocks = index_vec::IndexVec::new();
        callee_blocks.push(omni_mir::ir::BlockData {
            statements: vec![omni_mir::ir::Statement::Assign(
                omni_mir::ir::Place::local(callee_return),
                omni_mir::ir::Rvalue::BinaryOp(
                    omni_mir::ir::BinOp::Add,
                    omni_mir::ir::Operand::Copy(omni_mir::ir::Place::local(callee_arg)),
                    omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::Lit(ast::Lit::Int(1))),
                ),
            )],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });

        let mut caller_locals = index_vec::IndexVec::new();
        let caller_return = caller_locals
            .push(omni_mir::ir::LocalDecl { name: Some("_return".to_string()), ty: Some(int) });
        let function_pointer = caller_locals.push(omni_mir::ir::LocalDecl {
            name: Some("inc_pointer".to_string()),
            ty: Some(fn_ptr),
        });
        let mut caller_blocks = index_vec::IndexVec::new();
        caller_blocks.push(omni_mir::ir::BlockData {
            statements: vec![omni_mir::ir::Statement::Assign(
                omni_mir::ir::Place::local(function_pointer),
                omni_mir::ir::Rvalue::FnRef("inc".to_string()),
            )],
            terminator: Some(omni_mir::ir::Terminator::Call {
                func: omni_mir::ir::Operand::Copy(omni_mir::ir::Place::local(function_pointer)),
                args: vec![omni_mir::ir::Operand::Constant(omni_mir::ir::Constant::Lit(
                    ast::Lit::Int(41),
                ))],
                destination: Some(omni_mir::ir::Place::local(caller_return)),
                target: omni_mir::ir::BasicBlock::from_usize(1),
                cleanup: None,
            }),
        });
        caller_blocks.push(omni_mir::ir::BlockData {
            statements: vec![],
            terminator: Some(omni_mir::ir::Terminator::Return),
        });

        let mir = omni_mir::ir::MirProgram {
            tcx,
            functions: vec![
                omni_mir::ir::MirFunction {
                    name: "inc".to_string(),
                    params: vec![callee_arg],
                    return_place: callee_return,
                    return_type: ast::TypeSpec::Int,
                    body: omni_mir::ir::Body {
                        blocks: callee_blocks,
                        local_decls: callee_locals,
                        ..Default::default()
                    },
                },
                omni_mir::ir::MirFunction {
                    name: "omni_main".to_string(),
                    params: vec![],
                    return_place: caller_return,
                    return_type: ast::TypeSpec::Int,
                    body: omni_mir::ir::Body {
                        blocks: caller_blocks,
                        local_decls: caller_locals,
                        ..Default::default()
                    },
                },
            ],
            struct_defs: std::collections::HashMap::new(),
            enum_defs: std::collections::HashMap::new(),
        };
        let source = MonomorphizedProgram { functions: vec![callee_source, caller_source] };
        let object = compile_verified_mir_program(&source, &mir, &[])
            .expect("typed FnPtr call must pass verification and native emission");

        use object::{Object, ObjectSymbol};
        let object_prefix =
            object.iter().take(16).map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ");
        let object_file = object::File::parse(object.as_slice()).unwrap_or_else(|error| {
            panic!(
                "native object must be parseable ({} bytes, prefix [{object_prefix}]): {error}",
                object.len()
            )
        });
        let defined_symbols: Vec<String> = object_file
            .symbols()
            .filter(|symbol| symbol.is_definition())
            .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
            .collect();
        assert!(
            defined_symbols
                .iter()
                .any(|name| name == "omni_main" || name == "_omni_main"),
            "emitted object does not define the expected entry symbol; defined symbols: {defined_symbols:?}"
        );

        static SEQ: AtomicU64 = AtomicU64::new(0);
        let stem = format!(
            "omni-indirect-call-e2e-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let dir = std::env::temp_dir();
        let object_path = dir.join(format!("{stem}.o"));
        let shim_path = dir.join(format!("{stem}_shim.rs"));
        let exe_path = dir.join(format!("{stem}.exe"));
        fs::write(&object_path, object).expect("object write");
        fs::write(
            &shim_path,
            "unsafe extern \"C\" { fn omni_main() -> i64; }\nfn main() { std::process::exit(unsafe { omni_main() } as i32); }\n",
        )
        .expect("shim write");

        let link = Command::new("rustc")
            .arg("--edition=2021")
            .arg(&shim_path)
            .arg("-o")
            .arg(&exe_path)
            .arg("-C")
            .arg(format!("link-arg={}", object_path.display()))
            .output()
            .expect("rustc must be available for the native link test");
        assert!(
            link.status.success(),
            "rustc link failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&link.stdout),
            String::from_utf8_lossy(&link.stderr)
        );

        let run = Command::new(&exe_path).status().expect("indirect-call executable must run");
        assert_eq!(run.code(), Some(42));

        fs::remove_file(object_path).ok();
        fs::remove_file(shim_path).ok();
        fs::remove_file(exe_path).ok();
    }

    #[test]
    fn test_compile_monomorphized_program_success() {
        let prog = MonomorphizedProgram {
            functions: vec![ast::GenericFnDef {
                name: "main".to_string(),
                type_params: vec![],
                bounds: vec![],
                params: vec![],
                return_type: ast::TypeSpec::Unit,
                effects: Default::default(),
                capabilities: vec![],
                body: ast::Expr::Block(vec![]),
            }],
        };

        let res = compile_monomorphized_program(&prog);
        assert!(res.is_ok(), "Valid monomorphized program compiles to object");
        let bytes = res.unwrap();
        assert!(!bytes.is_empty(), "Object bytes must not be empty");
    }

    #[test]
    fn test_compile_monomorphized_program_int_return_and_call() {
        let callee = ast::GenericFnDef {
            name: "inc".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![("x".to_string(), ast::TypeSpec::Int)],
            return_type: ast::TypeSpec::Int,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Binary {
                op: ast::BinOp::Add,
                lhs: Box::new(ast::Expr::Var("x".to_string())),
                rhs: Box::new(ast::Expr::Literal(ast::Lit::Int(1))),
            },
        };
        let caller = ast::GenericFnDef {
            name: "main".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Int,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Call {
                func: "inc".to_string(),
                generic_args: vec![],
                args: vec![ast::Expr::Literal(ast::Lit::Int(41))],
            },
        };

        let bytes = compile_monomorphized_program(&MonomorphizedProgram {
            functions: vec![callee, caller],
        })
        .expect("typed MIR with a concrete call must compile");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn test_compile_monomorphized_program_unit_call_has_no_result() {
        let callee = ast::GenericFnDef {
            name: "touch".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Unit,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Block(vec![]),
        };
        let caller = ast::GenericFnDef {
            name: "main".to_string(),
            type_params: vec![],
            bounds: vec![],
            params: vec![],
            return_type: ast::TypeSpec::Unit,
            effects: Default::default(),
            capabilities: vec![],
            body: ast::Expr::Call { func: "touch".to_string(), generic_args: vec![], args: vec![] },
        };

        let bytes = compile_monomorphized_program(&MonomorphizedProgram {
            functions: vec![callee, caller],
        })
        .expect("Unit call must compile without fabricating a result");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn test_compile_monomorphized_program_bool_comparison() {
        let prog = MonomorphizedProgram {
            functions: vec![ast::GenericFnDef {
                name: "main".to_string(),
                type_params: vec![],
                bounds: vec![],
                params: vec![],
                return_type: ast::TypeSpec::Bool,
                effects: Default::default(),
                capabilities: vec![],
                body: ast::Expr::Binary {
                    op: ast::BinOp::Eq,
                    lhs: Box::new(ast::Expr::Literal(ast::Lit::Int(1))),
                    rhs: Box::new(ast::Expr::Literal(ast::Lit::Int(1))),
                },
            }],
        };

        let bytes = compile_monomorphized_program(&prog)
            .expect("boolean comparison must have a concrete native representation");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn test_compile_monomorphized_program_logical_not() {
        let prog = MonomorphizedProgram {
            functions: vec![ast::GenericFnDef {
                name: "main".to_string(),
                type_params: vec![],
                bounds: vec![],
                params: vec![],
                return_type: ast::TypeSpec::Bool,
                effects: Default::default(),
                capabilities: vec![],
                body: ast::Expr::Unary {
                    op: ast::UnOp::Not,
                    expr: Box::new(ast::Expr::Literal(ast::Lit::Bool(false))),
                },
            }],
        };

        let bytes = compile_monomorphized_program(&prog)
            .expect("logical boolean not must have a concrete native representation");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn test_compile_monomorphized_program_fails_on_unresolved_generic() {
        let prog = MonomorphizedProgram {
            functions: vec![ast::GenericFnDef {
                name: "unresolved".to_string(),
                type_params: vec!["T".to_string()],
                bounds: vec![],
                params: vec![],
                return_type: ast::TypeSpec::Unit,
                effects: Default::default(),
                capabilities: vec![],
                body: ast::Expr::Literal(ast::Lit::Int(42)),
            }],
        };

        let res = compile_monomorphized_program(&prog);
        assert!(res.is_err(), "Must fail closed if generic parameter remains unresolved");
        assert!(res.unwrap_err().contains("unresolved type parameters"));
    }
}
