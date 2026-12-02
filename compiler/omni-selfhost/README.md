# Omni Self-Hosting Compiler Architecture and Bootstrap Strategy

This document specifies the self-hosting architecture for the Omni programming language compiler and runtime in accordance with Part XIV of `OMNI - Master Project Vision, Historical Requirements, Research Charter, Implementation Mandate and Continuous Evolution Policy.md` and the Stage-0/Stage-1/Stage-2 bootstrap charter.

## 1. Principles of Self-Hosting in Omni

Per §20 of the Master Charter:
- Self-hosting is an important developmental milestone, not the ultimate definition of correctness.
- A trusted initial compiler (the Rust-based `omni-driver` and compiler suite) acts as the trusted seed.
- Diverse Double Compilation (DDC) and compiler-stage comparison ensure bootstrap integrity and protect against compiler trust compromise (Thomson-style Trojan insertions).

## 2. Bootstrap Pipeline Stages

```
   +--------------------+
   |   Stage 0 (Seed)   |  Written in Rust: omni-lex, omni-parse, omni-types, omni-mir,
   |     (Trusted)      |  omni-verify, omni-machine, omni-codegen, omni-driver.
   +---------+----------+
             |
             | Compiles Stage 1 Omni source
             v
   +--------------------+
   |  Stage 1 (Omni)    |  Written in Omni: self-hosting lexer (lexer.omni),
   | (Initial Bootstrap)|  parser (parser.omni), type analyzer, and MIR emitter.
   +---------+----------+
             |
             | Compiles Stage 2 Omni source
             v
   +--------------------+
   |  Stage 2 (Fixed)   |  Self-built Omni compiler: compiles itself into Stage 3.
   |  (Self-Hosting)    |  Stage 2 and Stage 3 outputs must converge identically.
   +--------------------+
```

## 3. Experimental Omni-written micro-prototypes (not operational compiler stages)

The files below are early experiments written in Omni. They exercise the Stage-0 Rust compiler on real Omni syntax and explore compiler representations, but they are **hand-authored experiments, not operational compiler stages** and must not be described as a working self-hosted frontend or compiler. They do not yet form a complete lexer → parser → type-checker → MIR → codegen pipeline, cannot compile arbitrary Omni source, and there is no module/linker story between `.omni` files.

All five fixtures are **input-driven**: each reads real source bytes from the host driver via `input_len`/`input_byte` (none embeds fixed input tables), and all five pass interpreter-vs-native differential agreement (the interpreter reference machine and the native Cranelift backend print the identical `print_int` result on each fixture's own source), verified by `test_self_host_lexer_emits_identical_token_streams` and the `test_native_*_agrees_with_interpreter_on_real_source` tests in `compiler/omni-driver/tests/cli_smoke.rs`. The chain test `test_self_host_lexer_to_parser_chain_agrees` additionally verifies that the lexer's emitted token-kind stream is consumed by the parser's token-stream mode under both backends, so lexer → parser is genuinely connected in the differential harness.

1. **`lexer.omni` — input-driven token-stream emitter**
   - Scans real source bytes via `input_len`/`input_byte` and emits `(kind, start, length)` triples per token plus an EOF sentinel (kind 0), one `print_int` per line.
   - Recognizes identifiers/keywords (`fn`, `let`, `mut`, `struct`, `return`, `if`, `else`, `while`), integer literals, and single + multi-char punctuation (`->`, `==`, `!=`, `<=`, `>=`, `<<`, `>>`, `&&`, `||`).
   - Does not yet implement the full normative lexical contract: arbitrary source input beyond the byte subset scanned, full Unicode identifiers, complete literal/comment/trivia handling, source-span diagnostics, malformed-input behavior or recovery.

2. **`parser.omni` — genuine recursive-descent parser with precedence climbing**
   - Reads real source bytes via `input_len`/`input_byte` and tokenizes them
     (identifiers, integer literals, punctuation, multi-char operators).
   - When every input byte is a valid lexer token kind (0-38), enters
     token-stream mode and consumes token kinds from the lexer's output,
     as exercised by `test_self_host_lexer_to_parser_chain_agrees`.
   - Implements genuine recursive-descent parsing with precedence climbing
     for binary operators, recognizing the Edition 1 expression grammar
     (literals, identifiers, parenthesized expressions, blocks, unary `-`/`!`,
     binary `+`-`-`*`/`/`/`==`/`!=`/`<`/`<=`/`>`/`>=`/`&&`/`||`, assignments),
     declarations (`fn`, `struct`, `let`), statements (`return`, `if`/`else`,
     `while`, blocks, expression statements), and top-level declarations.
   - Returns a deterministic structural hash derived from the parsed AST.
   - All hash arithmetic is bounded with `% pos_mod()` to prevent overflow;
     every parse loop advances at least one position to prevent infinite loops.
   - `match_kind_src` correctly dispatches between source-text tokenization
     and token-stream kind reading based on input mode.

3. **`names.omni` — input-driven name resolver simulator**
   - Scans real source bytes via `input_len`/`input_byte`, collects identifiers with their lexical scope level (`{`/`}` open/close a scope), and simulates shadowing resolution on the scanned symbols.
   - Emits `count * 10000 + shadowed * 100 + total`. Expected differential value: `2550016`.
   - Not connected to parsed identifiers or declarations; does not implement general module, namespace, declaration, visibility or error-resolution behavior.

4. **`types.omni` — input-driven type analyzer**
   - Reads real source bytes via `input_len`/`input_byte`, tokenizes binary operators, and type-checks each scanned operator with `i64` operands via `check_binary_op_type`, accumulating a purely input-derived result (`op_hash + op_count * 100 + type_sum`).
   - Expected differential value: `55561`.
   - Not connected to parsed expressions or resolved symbols; does not implement a general type representation, unification, inference, generics, traits, effects or diagnostics.

5. **`mir.omni` — input-driven MIR generator**
   - Reads real source bytes via `input_len`/`input_byte`, folds every byte into a hash, then emits statements and terminators (`emit_assign_binary`, `emit_assign_use`, `emit_return`, `emit_switch_int`, `encode_statement`, `encode_terminator`) derived from the hash so the result is a pure function of the input.
   - Expected differential value: `1072913`.
   - Does not lower parsed or typed source, define the production MIR data model, run MIR verification, or establish semantic preservation.

The interpreter/native execution of these fixtures demonstrates that the particular fixture computations run identically through both execution paths; it does **not** establish that the files implement the corresponding compiler subsystems, conform to the complete Edition 1 rules, or are semantically equivalent to the Rust implementation.

## 4. Known Gaps

- **`read_file` native support is implemented.** `read_file_len(path: String)` / `read_file_byte(path: String, index: Int)` are now lowered natively through `emit_read_file_builtin` in `compiler/omni-codegen/src/lib.rs`, using `TyKind::String`'s `(ptr: I64, len: I64)` aggregate ABI and libc `fopen`/`fseek`/`ftell`/`fgetc`/`fclose`/`malloc`/`free`. Edition 1 conformance tests (`test_read_file_len_native_agrees_with_interpreter`, `test_read_file_len_single_byte_native_agrees_with_interpreter`, `test_read_file_len_empty_file_native_agrees_with_interpreter`) verify interpreter/native agreement via `read_file_len(path) + read_file_byte(path, 0)` (`"hello\n"` → 110, `"A"` → 66, `""` → 0). Self-hosted components can now read arbitrary source from disk natively via `read_file`, in addition to the driver-passed `input_len`/`input_byte` builtins.

## 5. Self-Hosting Qualification Status

The bootstrap pipeline in §2 describes the end goal (Stage 0 Rust seed → Stage 1 Omni → Stage 2 self-built Omni → Stage 3 convergence). Current state:

- **Stage 0 (Rust seed)**: complete and available as the permanent validation oracle and differential test harness (`omni-driver`, `omni-lex`, `omni-parse`, `omni-types`, `omni-mir`, `omni-verify`, `omni-machine`, `omni-codegen`).
- **Stage 1 (Omni components)**: lexer.omni and parser.omni are input-driven
  and pass interpreter-vs-native differential agreement on their own source.
  parser.omni is now a genuine recursive-descent parser with precedence
  climbing that recognizes productions, constructs a deterministic structural
  hash, and correctly consumes the lexer's token-kind stream in token-stream
  mode (verified by `test_self_host_lexer_to_parser_chain_agrees`). The
  fixtures are **not yet a composable compiler pipeline** and cannot compile
  arbitrary Omni source — names.omni, types.omni, and mir.omni remain
  input-driven simulations not connected to parsed/declared/resolved
  representations.
- **Stage 2 (Self-built Omni compiler) / Stage 3 (convergence)**: not yet implemented. No self-build, DDC, stage comparison, deterministic artifact, provenance, or recovery infrastructure exists in the tree.

Qualifying reproducible self-hosting requires an Omni-written compiler that can parse, type-check, lower, and emit executable output for Omni source, followed by self-build (Stage 1 compiles Stage 2), stage comparison, deterministic artifacts, provenance and recovery. None of that exists yet; it remains future work.

## 4. Verification & Conformance

- The Stage-0 Rust compiler remains available as a permanent validation oracle and differential test harness.
- All self-hosted stages execute against the authoritative normative Edition-1 test corpus.
