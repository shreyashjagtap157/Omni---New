//! Abstract Machine Interpreter implementation.
//!
//! This is the reference abstract machine for Omni that executes MIR (Mid-Level IR)
//! with proper operand evaluation, statement interpretation, and control flow.

use omni_mir::ast::Lit;
use omni_mir::ir::*;
use omni_mir::Ty;
use omni_mir::{CapabilityContext, Effect, EffectRow};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;

/// The main abstract machine interpreter that executes MIR programs.
pub struct Interpreter {
    /// The MIR program being executed
    program: MirProgram,
    /// Current function being executed
    current_function: Option<Rc<MirFunction>>,
    /// Current basic block being executed
    current_block: Option<BasicBlock>,
    /// Local variable storage (indexed by Local)
    locals: HashMap<Local, Value>,
    /// Memory allocation tracking
    memory: Memory,
    /// Effect tracking for the current execution context
    effects: EffectRow,
    /// Capability context for the current execution
    capabilities: CapabilityContext,
    /// Call stack for tracking function calls
    call_stack: Vec<CallFrame>,
    /// Error diagnostics
    diagnostics: Vec<Diagnostic>,
    /// Source bytes fed from the host driver for input-driven self-host components.
    /// Populated by `set_source_bytes` before execution; read by the `input_byte`
    /// and `input_len` interpreter builtins.
    source_bytes: Vec<u8>,
}

/// A value in the abstract machine
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Integer value
    Int(i64),
    /// Floating point value
    Float(f64),
    /// Boolean value
    Bool(bool),
    /// Character value
    Char(char),
    /// Byte value
    Byte(u8),
    /// String value
    String(String),
    /// Unit value
    Unit,
    /// Tuple value
    Tuple(Vec<Value>),
    /// Array value
    Array(Vec<Value>),
    /// Reference to a logically borrowed MIR place.
    Reference(ReferenceValue),
    /// Function reference
    FunctionRef(String),
    /// Enum variant
    EnumVariant { enum_name: String, variant: String, fields: Vec<Value> },
    /// Struct value
    Struct { name: String, fields: HashMap<String, Value> },
    /// Range value preserving its endpoint values and boundary mode.
    Range { start: Box<Value>, end: Box<Value>, inclusive: bool },
    /// Uninitialized value (for tracking definite initialization)
    Uninit,
}

/// A place value that includes allocation information
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceValue {
    pub alloc_id: u64,
    pub offset: usize,
    pub size: usize,
}

/// A logical borrow used by the reference machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceValue {
    pub frame: usize,
    pub place: Place,
    pub mutable: bool,
}

/// A call frame tracks function execution state
#[derive(Debug, Clone)]
pub struct CallFrame {
    pub function_name: String,
    pub return_place: Option<Place>,
    pub return_block: BasicBlock,
    pub caller_locals: HashMap<Local, Value>,
}

/// Diagnostic information for errors and warnings
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub level: DiagnosticLevel,
    pub message: String,
    pub location: Option<SourceLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticLevel {
    Error,
    Warning,
    Note,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
    pub block: BasicBlock,
    pub statement_index: Option<usize>,
}

/// Execution errors
#[derive(Debug, Clone)]
pub enum ExecutionError {
    /// Invalid operand evaluation
    InvalidOperand { operand: Operand, message: String },
    /// Invalid rvalue evaluation
    InvalidRvalue { rvalue: Box<Rvalue>, message: String },
    /// Control flow error
    ControlFlowError { message: String },
    /// Bounds check failure
    BoundsCheckFailed { index: i64, length: usize },
    /// Type mismatch
    TypeMismatch { expected: String, actual: String },
    /// Division by zero
    DivisionByZero,
    /// Invalid function call
    InvalidFunctionCall { function: String, message: String },
    /// Memory access error
    MemoryAccessError { message: String },
    /// Arithmetic operation violated Edition 1's checked numeric semantics.
    ArithmeticFault { operation: String },
    /// Effect violation
    EffectViolation { effect: Effect, function: String },
    /// Capability violation
    CapabilityViolation { capability: String, function: String },
    /// Unreachable code
    UnreachableCode,
    /// Invalid projection
    InvalidProjection { place: Place, message: String },
}

impl std::fmt::Display for ExecutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExecutionError::InvalidOperand { operand, message } => {
                write!(f, "Invalid operand {:?}: {}", operand, message)
            }
            ExecutionError::InvalidRvalue { rvalue, message } => {
                write!(f, "Invalid rvalue {:?}: {}", rvalue, message)
            }
            ExecutionError::ControlFlowError { message } => {
                write!(f, "Control flow error: {}", message)
            }
            ExecutionError::BoundsCheckFailed { index, length } => {
                write!(f, "Bounds check failed: index {} >= length {}", index, length)
            }
            ExecutionError::TypeMismatch { expected, actual } => {
                write!(f, "Type mismatch: expected {}, got {}", expected, actual)
            }
            ExecutionError::DivisionByZero => {
                write!(f, "Division by zero")
            }
            ExecutionError::InvalidFunctionCall { function, message } => {
                write!(f, "Invalid function call to {}: {}", function, message)
            }
            ExecutionError::MemoryAccessError { message } => {
                write!(f, "Memory access error: {}", message)
            }
            ExecutionError::ArithmeticFault { operation } => {
                write!(f, "Arithmetic fault: {}", operation)
            }
            ExecutionError::EffectViolation { effect, function } => {
                write!(f, "Effect violation: {} not allowed in function {}", effect, function)
            }
            ExecutionError::CapabilityViolation { capability, function } => {
                write!(
                    f,
                    "Capability violation: {} not available in function {}",
                    capability, function
                )
            }
            ExecutionError::UnreachableCode => {
                write!(f, "Reached unreachable code")
            }
            ExecutionError::InvalidProjection { place, message } => {
                write!(f, "Invalid projection for place {}: {}", place, message)
            }
        }
    }
}

impl std::error::Error for ExecutionError {}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpreter {
    /// Create a new interpreter with the given MIR program
    pub fn new_with_program(program: MirProgram) -> Self {
        Self {
            program,
            current_function: None,
            current_block: None,
            locals: HashMap::new(),
            memory: Memory::new(),
            effects: EffectRow::pure(),
            capabilities: CapabilityContext::new(),
            call_stack: Vec::new(),
            diagnostics: Vec::new(),
            source_bytes: Vec::new(),
        }
    }

    /// Set the source bytes available to the `input_byte` / `input_len` builtins.
    pub fn set_source_bytes(&mut self, bytes: Vec<u8>) {
        self.source_bytes = bytes;
    }

    /// Create a new empty interpreter
    pub fn new() -> Self {
        Self::new_with_program(MirProgram {
            tcx: Default::default(),
            functions: Vec::new(),
            struct_defs: HashMap::new(),
            enum_defs: HashMap::new(),
        })
    }

    /// Execute a MIR function by name
    pub fn execute_function(
        &mut self,
        function_name: &str,
        args: Vec<Value>,
    ) -> Result<Value, ExecutionError> {
        // Find the function in the program
        let function =
            self.program.functions.iter().find(|f| f.name == function_name).ok_or_else(|| {
                ExecutionError::InvalidFunctionCall {
                    function: function_name.to_string(),
                    message: "Function not found".to_string(),
                }
            })?;

        // Create a copy of the function for execution
        let function_rc = Rc::new(function.clone());
        self.current_function = Some(function_rc.clone());

        // Initialize locals with arguments
        self.locals.clear();
        for (i, arg) in args.into_iter().enumerate() {
            let local =
                function.params.get(i).ok_or_else(|| ExecutionError::InvalidFunctionCall {
                    function: function_name.to_string(),
                    message: format!(
                        "Argument count mismatch: expected {}, got {}",
                        function.params.len(),
                        i + 1
                    ),
                })?;
            self.locals.insert(*local, arg);
        }

        // Initialize return place
        self.locals.insert(function.return_place, Value::Uninit);

        // Start execution from the first basic block
        if function.body.blocks.is_empty() {
            return Err(ExecutionError::ControlFlowError {
                message: "Function has no basic blocks".to_string(),
            });
        }

        self.current_block = Some(BasicBlock::from(0));

        // Execute the function
        let result = self.execute_function_body(function_rc);

        // Clean up
        self.current_function = None;
        self.current_block = None;
        self.locals.clear();

        result
    }

    /// Execute the body of a function
    fn execute_function_body(
        &mut self,
        function: Rc<MirFunction>,
    ) -> Result<Value, ExecutionError> {
        let mut current_block = self.current_block.ok_or_else(|| {
            ExecutionError::ControlFlowError { message: "No current block".to_string() }
        })?;

        loop {
            let block_data = &function.body.blocks[current_block];

            // Execute statements in the block
            for (stmt_index, statement) in block_data.statements.iter().enumerate() {
                self.execute_statement(statement, function.clone(), current_block, stmt_index)?;
            }

            // Execute terminator
            let terminator = block_data.terminator.as_ref().ok_or_else(|| {
                ExecutionError::ControlFlowError { message: "Block missing terminator".to_string() }
            })?;

            match self.execute_terminator(terminator, function.clone(), current_block)? {
                ControlFlow::Next(next_block) => {
                    current_block = next_block;
                    self.current_block = Some(next_block);
                }
                ControlFlow::Return(value) => {
                    return Ok(value);
                }
                ControlFlow::Unreachable => {
                    return Err(ExecutionError::UnreachableCode);
                }
            }
        }
    }

    /// Execute a statement
    fn execute_statement(
        &mut self,
        statement: &Statement,
        function: Rc<MirFunction>,
        _block: BasicBlock,
        _stmt_index: usize,
    ) -> Result<(), ExecutionError> {
        match statement {
            Statement::Assign(place, rvalue) => {
                let value = self.evaluate_rvalue(rvalue, function.clone())?;
                self.assign_place(place, value)?;
            }
            Statement::Drop(place) => {
                self.execute_drop(place, function.clone())?;
            }
            Statement::BoundsCheck { index, length } => {
                self.execute_bounds_check(*index, *length, function.clone())?;
            }
            Statement::Assume(assumption) => {
                self.execute_assumption(assumption, function.clone())?;
            }
        }
        Ok(())
    }

    /// Execute a terminator
    fn execute_terminator(
        &mut self,
        terminator: &Terminator,
        function: Rc<MirFunction>,
        _block: BasicBlock,
    ) -> Result<ControlFlow, ExecutionError> {
        match terminator {
            Terminator::Goto(target) => Ok(ControlFlow::Next(*target)),
            Terminator::SwitchInt { discr, targets, otherwise } => {
                let value = self.evaluate_operand(discr, function.clone())?;
                let discriminant = match value {
                    Value::Int(i) => i as u64,
                    Value::Bool(b) => b as u64,
                    _ => {
                        return Err(ExecutionError::InvalidOperand {
                            operand: discr.clone(),
                            message: "Switch discriminant must be integer or boolean".to_string(),
                        })
                    }
                };
                for (val, target) in targets {
                    if *val == discriminant {
                        return Ok(ControlFlow::Next(*target));
                    }
                }
                Ok(ControlFlow::Next(*otherwise))
            }
            Terminator::SwitchEnum { place, enum_name, targets, otherwise } => {
                let value = self.get_place_value(place, function.clone())?;
                let variant = match value {
                    Value::EnumVariant { enum_name: actual_name, variant, .. }
                        if actual_name == *enum_name =>
                    {
                        variant
                    }
                    Value::EnumVariant { enum_name: actual_name, .. } => {
                        return Err(ExecutionError::InvalidOperand {
                            operand: Operand::Copy(place.clone()),
                            message: format!(
                                "Enum switch expected '{}', found '{}'",
                                enum_name, actual_name
                            ),
                        });
                    }
                    other => {
                        return Err(ExecutionError::InvalidOperand {
                            operand: Operand::Copy(place.clone()),
                            message: format!(
                                "Enum switch expected '{}', found {:?}",
                                enum_name, other
                            ),
                        });
                    }
                };
                for (target_variant, target) in targets {
                    if *target_variant == variant {
                        return Ok(ControlFlow::Next(*target));
                    }
                }
                Ok(ControlFlow::Next(*otherwise))
            }
            Terminator::Call { func, args, destination, target, cleanup: _ } => {
                let func_value = self.evaluate_operand(func, function.clone())?;
                let arg_values: Vec<Value> = args
                    .iter()
                    .map(|arg| self.evaluate_operand(arg, function.clone()))
                    .collect::<Result<_, _>>()?;

                let result = self.execute_call(&func_value, &arg_values, function.clone())?;

                // Store result in destination if provided
                if let Some(place) = destination {
                    self.assign_place(place, result)?;
                }

                // Go to the target block
                Ok(ControlFlow::Next(*target))
            }
            Terminator::Return => {
                // Read the return value through the same place path as any
                // other read, so returning without producing a value is
                // reported instead of yielding `Uninit`.
                let return_place = function.return_place;
                let return_value =
                    self.get_place_value(&Place::local(return_place), function.clone())?;

                Ok(ControlFlow::Return(return_value))
            }
            Terminator::Unreachable => Ok(ControlFlow::Unreachable),
        }
    }

    /// Evaluate an operand to a value
    fn evaluate_operand(
        &mut self,
        operand: &Operand,
        function: Rc<MirFunction>,
    ) -> Result<Value, ExecutionError> {
        match operand {
            Operand::Copy(place) => self.get_place_value(place, function),
            Operand::Move(place) => {
                let value = self.get_place_value(place, function)?;
                // Mark the place as moved (invalidated)
                self.invalidate_place(place);
                Ok(value)
            }
            Operand::Constant(constant) => self.evaluate_constant(constant),
        }
    }

    /// Evaluate a constant to a value
    fn evaluate_constant(&self, constant: &Constant) -> Result<Value, ExecutionError> {
        match constant {
            Constant::Lit(lit) => match lit {
                Lit::Int(i) => Ok(Value::Int(*i)),
                Lit::Float(bits) => Ok(Value::Float(f64::from_bits(*bits))),
                Lit::Bool(b) => Ok(Value::Bool(*b)),
                Lit::Char(c) => Ok(Value::Char(*c)),
                Lit::Byte(b) => Ok(Value::Byte(*b)),
                Lit::String(s) => Ok(Value::String(s.clone())),
            },
            Constant::FnRef(name) => Ok(Value::FunctionRef(name.clone())),
        }
    }

    /// Evaluate an rvalue to a value
    fn evaluate_rvalue(
        &mut self,
        rvalue: &Rvalue,
        function: Rc<MirFunction>,
    ) -> Result<Value, ExecutionError> {
        match rvalue {
            Rvalue::Use(operand) => self.evaluate_operand(operand, function),
            Rvalue::BinaryOp(op, left, right) => {
                let left_val = self.evaluate_operand(left, function.clone())?;
                let right_val = self.evaluate_operand(right, function)?;
                self.execute_binary_op(*op, left_val, right_val)
            }
            Rvalue::UnaryOp(op, operand) => {
                let val = self.evaluate_operand(operand, function)?;
                self.execute_unary_op(*op, val)
            }
            Rvalue::Reference { place, mutable, .. } => Ok(Value::Reference(ReferenceValue {
                frame: self.call_stack.len(),
                place: place.clone(),
                mutable: *mutable,
            })),
            Rvalue::FnRef(name) => Ok(Value::FunctionRef(name.clone())),
            Rvalue::Cast { operand, from, to } => {
                let val = self.evaluate_operand(operand, function)?;
                self.execute_cast(val, from, to)
            }
            Rvalue::Aggregate { kind, operands, ty } => {
                let values: Vec<Value> = operands
                    .iter()
                    .map(|op| self.evaluate_operand(op, function.clone()))
                    .collect::<Result<_, _>>()?;
                self.execute_aggregate(*kind, values, ty)
            }
            Rvalue::Struct { name, fields, ty: _ } => {
                let mut field_map = HashMap::new();
                for (field_name, operand) in fields {
                    let value = self.evaluate_operand(operand, function.clone())?;
                    field_map.insert(field_name.clone(), value);
                }
                Ok(Value::Struct { name: name.clone(), fields: field_map })
            }
            Rvalue::EnumVariant { enum_name, variant, operands, ty: _ } => {
                let values: Vec<Value> = operands
                    .iter()
                    .map(|op| self.evaluate_operand(op, function.clone()))
                    .collect::<Result<_, _>>()?;
                Ok(Value::EnumVariant {
                    enum_name: enum_name.clone(),
                    variant: variant.clone(),
                    fields: values,
                })
            }
            Rvalue::EnumField { base, enum_name, variant, index, .. } => {
                let value = self.evaluate_operand(base, function)?;
                match value {
                    Value::EnumVariant {
                        enum_name: actual_enum,
                        variant: actual_variant,
                        fields,
                    } if actual_enum == *enum_name && actual_variant == *variant => {
                        fields.get(*index).cloned().ok_or_else(|| ExecutionError::InvalidOperand {
                            operand: base.clone(),
                            message: format!(
                                "Enum payload index {} is out of range for '{}::{}'",
                                index, enum_name, variant
                            ),
                        })
                    }
                    Value::EnumVariant {
                        enum_name: actual_enum, variant: actual_variant, ..
                    } => Err(ExecutionError::InvalidOperand {
                        operand: base.clone(),
                        message: format!(
                            "Enum payload expected '{}::{}', found '{}::{}'",
                            enum_name, variant, actual_enum, actual_variant
                        ),
                    }),
                    other => Err(ExecutionError::InvalidOperand {
                        operand: base.clone(),
                        message: format!(
                            "Enum payload expected '{}::{}', found {:?}",
                            enum_name, variant, other
                        ),
                    }),
                }
            }
            Rvalue::Range { start, end, inclusive, ty } => {
                let start_val = self.evaluate_operand(start, function.clone())?;
                let end_val = self.evaluate_operand(end, function)?;
                self.execute_range(start_val, end_val, *inclusive, ty)
            }
            Rvalue::Field { base, field, ty: _ } => {
                let projection_place = match base {
                    Operand::Copy(place) | Operand::Move(place) => place.clone(),
                    Operand::Constant(_) => Place::local(function.return_place),
                };
                let base_val = self.evaluate_operand(base, function.clone())?;
                self.execute_field_projection(base_val, field, &projection_place)
            }
            Rvalue::Index { base, index, ty: _ } => {
                let projection_place = match base {
                    Operand::Copy(place) | Operand::Move(place) => place.clone(),
                    Operand::Constant(_) => Place::local(function.return_place),
                };
                let base_val = self.evaluate_operand(base, function.clone())?;
                let index_val = self.evaluate_operand(index, function)?;
                self.execute_index_projection(base_val, index_val, &projection_place)
            }
        }
    }

    /// Execute a binary operation using the Edition 1 checked numeric rules.
    fn execute_binary_op(
        &self,
        op: BinOp,
        left: Value,
        right: Value,
    ) -> Result<Value, ExecutionError> {
        match (op, left, right) {
            (BinOp::Add, Value::Int(l), Value::Int(r)) => {
                l.checked_add(r).map(Value::Int).ok_or_else(|| ExecutionError::ArithmeticFault {
                    operation: format!("{l} + {r} overflows"),
                })
            }
            (BinOp::Sub, Value::Int(l), Value::Int(r)) => {
                l.checked_sub(r).map(Value::Int).ok_or_else(|| ExecutionError::ArithmeticFault {
                    operation: format!("{l} - {r} overflows"),
                })
            }
            (BinOp::Mul, Value::Int(l), Value::Int(r)) => {
                l.checked_mul(r).map(Value::Int).ok_or_else(|| ExecutionError::ArithmeticFault {
                    operation: format!("{l} * {r} overflows"),
                })
            }
            (BinOp::Div, Value::Int(l), Value::Int(r)) => {
                if r == 0 {
                    Err(ExecutionError::DivisionByZero)
                } else if l == i64::MIN && r == -1 {
                    Err(ExecutionError::ArithmeticFault {
                        operation: format!("{l} / {r} overflows"),
                    })
                } else {
                    Ok(Value::Int(l / r))
                }
            }
            (BinOp::Rem, Value::Int(l), Value::Int(r)) => {
                if r == 0 {
                    Err(ExecutionError::DivisionByZero)
                } else if l == i64::MIN && r == -1 {
                    Err(ExecutionError::ArithmeticFault {
                        operation: format!("{l} % {r} is undefined"),
                    })
                } else {
                    Ok(Value::Int(l % r))
                }
            }
            (BinOp::BitAnd, Value::Int(l), Value::Int(r)) => Ok(Value::Int(l & r)),
            (BinOp::BitOr, Value::Int(l), Value::Int(r)) => Ok(Value::Int(l | r)),
            (BinOp::BitXor, Value::Int(l), Value::Int(r)) => Ok(Value::Int(l ^ r)),
            (BinOp::Shl, Value::Int(l), Value::Int(r)) => {
                let shift = u32::try_from(r).map_err(|_| ExecutionError::ArithmeticFault {
                    operation: format!("negative shift count {r}"),
                })?;
                if shift >= i64::BITS {
                    return Err(ExecutionError::ArithmeticFault {
                        operation: format!("shift count {r} is outside 0..{}", i64::BITS),
                    });
                }
                l.checked_shl(shift).map(Value::Int).ok_or_else(|| {
                    ExecutionError::ArithmeticFault {
                        operation: format!("shift {l} << {r} overflows"),
                    }
                })
            }
            (BinOp::Shr, Value::Int(l), Value::Int(r)) => {
                let shift = u32::try_from(r).map_err(|_| ExecutionError::ArithmeticFault {
                    operation: format!("negative shift count {r}"),
                })?;
                if shift >= i64::BITS {
                    return Err(ExecutionError::ArithmeticFault {
                        operation: format!("shift count {r} is outside 0..{}", i64::BITS),
                    });
                }
                Ok(Value::Int(l >> shift))
            }
            (BinOp::Eq, Value::Int(l), Value::Int(r)) => Ok(Value::Bool(l == r)),
            (BinOp::Ne, Value::Int(l), Value::Int(r)) => Ok(Value::Bool(l != r)),
            (BinOp::Lt, Value::Int(l), Value::Int(r)) => Ok(Value::Bool(l < r)),
            (BinOp::Le, Value::Int(l), Value::Int(r)) => Ok(Value::Bool(l <= r)),
            (BinOp::Gt, Value::Int(l), Value::Int(r)) => Ok(Value::Bool(l > r)),
            (BinOp::Ge, Value::Int(l), Value::Int(r)) => Ok(Value::Bool(l >= r)),
            (BinOp::Add, Value::Float(l), Value::Float(r)) => Ok(Value::Float(l + r)),
            (BinOp::Sub, Value::Float(l), Value::Float(r)) => Ok(Value::Float(l - r)),
            (BinOp::Mul, Value::Float(l), Value::Float(r)) => Ok(Value::Float(l * r)),
            (BinOp::Div, Value::Float(l), Value::Float(r)) => Ok(Value::Float(l / r)),
            (BinOp::Eq, Value::Float(l), Value::Float(r)) => Ok(Value::Bool(l == r)),
            (BinOp::Ne, Value::Float(l), Value::Float(r)) => Ok(Value::Bool(l != r)),
            (BinOp::Lt, Value::Float(l), Value::Float(r)) => Ok(Value::Bool(l < r)),
            (BinOp::Le, Value::Float(l), Value::Float(r)) => Ok(Value::Bool(l <= r)),
            (BinOp::Gt, Value::Float(l), Value::Float(r)) => Ok(Value::Bool(l > r)),
            (BinOp::Ge, Value::Float(l), Value::Float(r)) => Ok(Value::Bool(l >= r)),
            (BinOp::Eq, Value::Bool(l), Value::Bool(r)) => Ok(Value::Bool(l == r)),
            (BinOp::Ne, Value::Bool(l), Value::Bool(r)) => Ok(Value::Bool(l != r)),
            (BinOp::Eq, Value::String(l), Value::String(r)) => Ok(Value::Bool(l == r)),
            _ => Err(ExecutionError::InvalidRvalue {
                rvalue: Box::new(Rvalue::BinaryOp(
                    op,
                    Operand::Constant(Constant::Lit(Lit::Int(0))),
                    Operand::Constant(Constant::Lit(Lit::Int(0))),
                )),
                message: "Invalid binary operation operands".to_string(),
            }),
        }
    }

    /// Execute a unary operation
    fn execute_unary_op(&self, op: UnOp, operand: Value) -> Result<Value, ExecutionError> {
        match (op, operand) {
            (UnOp::Neg, Value::Int(i)) => i.checked_neg().map(Value::Int).ok_or_else(|| {
                ExecutionError::ArithmeticFault { operation: format!("negating {i} overflows") }
            }),
            (UnOp::Neg, Value::Float(value)) => Ok(Value::Float(-value)),
            (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnOp::BitNot, Value::Int(i)) => Ok(Value::Int(!i)),
            _ => Err(ExecutionError::InvalidRvalue {
                rvalue: Box::new(Rvalue::UnaryOp(
                    op,
                    Operand::Constant(Constant::Lit(Lit::Int(0))),
                )),
                message: "Invalid unary operation operand".to_string(),
            }),
        }
    }

    /// Execute an explicit numeric cast.
    ///
    /// The type checker permits casts only among Int/Byte/Char/Float.
    /// The reference machine performs the conversion rather than silently
    /// preserving the source value. Narrowing conversions trap on failure.
    fn execute_cast(&self, value: Value, from: &Ty, to: &Ty) -> Result<Value, ExecutionError> {
        use omni_mir::TyKind;

        let from_kind = self.program.tcx.get(*from);
        let to_kind = self.program.tcx.get(*to);

        match (from_kind, to_kind, value) {
            (TyKind::Int, TyKind::Int, Value::Int(v)) => Ok(Value::Int(v)),
            (TyKind::Byte, TyKind::Byte, Value::Byte(v)) => Ok(Value::Byte(v)),
            (TyKind::Char, TyKind::Char, Value::Char(v)) => Ok(Value::Char(v)),
            (TyKind::Float, TyKind::Float, Value::Float(v)) => Ok(Value::Float(v)),

            (TyKind::Int, TyKind::Float, Value::Int(v)) => Ok(Value::Float(v as f64)),
            (TyKind::Byte, TyKind::Float, Value::Byte(v)) => Ok(Value::Float(v as f64)),
            (TyKind::Char, TyKind::Float, Value::Char(v)) => Ok(Value::Float(v as u32 as f64)),

            (TyKind::Float, TyKind::Int, Value::Float(v))
                if v.is_finite() && v >= i64::MIN as f64 && v <= i64::MAX as f64 =>
            {
                Ok(Value::Int(v.trunc() as i64))
            }
            (TyKind::Float, TyKind::Byte, Value::Float(v))
                if v.is_finite() && v >= 0.0 && v <= u8::MAX as f64 =>
            {
                Ok(Value::Byte(v.trunc() as u8))
            }
            (TyKind::Float, TyKind::Char, Value::Float(v))
                if v.is_finite() && v >= 0.0 && v <= u32::MAX as f64 =>
            {
                let codepoint = v.trunc() as u32;
                char::from_u32(codepoint).map(Value::Char).ok_or_else(|| {
                    ExecutionError::TypeMismatch {
                        expected: "valid Unicode scalar value".to_string(),
                        actual: codepoint.to_string(),
                    }
                })
            }

            (TyKind::Int, TyKind::Byte, Value::Int(v)) => {
                u8::try_from(v).map(Value::Byte).map_err(|_| ExecutionError::TypeMismatch {
                    expected: "Byte range 0..=255".to_string(),
                    actual: v.to_string(),
                })
            }
            (TyKind::Int, TyKind::Char, Value::Int(v)) => {
                u32::try_from(v).ok().and_then(char::from_u32).map(Value::Char).ok_or_else(|| {
                    ExecutionError::TypeMismatch {
                        expected: "valid Unicode scalar value".to_string(),
                        actual: v.to_string(),
                    }
                })
            }
            (TyKind::Byte, TyKind::Int, Value::Byte(v)) => Ok(Value::Int(v as i64)),
            (TyKind::Char, TyKind::Int, Value::Char(v)) => Ok(Value::Int(v as u32 as i64)),
            (TyKind::Byte, TyKind::Char, Value::Byte(v)) => char::from_u32(v as u32)
                .map(Value::Char)
                .ok_or_else(|| ExecutionError::TypeMismatch {
                    expected: "valid Unicode scalar value".to_string(),
                    actual: v.to_string(),
                }),
            (TyKind::Char, TyKind::Byte, Value::Char(v)) => {
                let value = v as u32;
                if value <= u8::MAX as u32 {
                    Ok(Value::Byte(value as u8))
                } else {
                    Err(ExecutionError::TypeMismatch {
                        expected: "Byte range 0..=255".to_string(),
                        actual: value.to_string(),
                    })
                }
            }

            (from_kind, to_kind, value) => Err(ExecutionError::TypeMismatch {
                expected: format!("{:?}", to_kind),
                actual: format!("{:?} value from {:?}", from_kind, value),
            }),
        }
    }

    /// Execute an aggregate construction
    fn execute_aggregate(
        &self,
        kind: AggregateKind,
        values: Vec<Value>,
        _ty: &Ty,
    ) -> Result<Value, ExecutionError> {
        match kind {
            AggregateKind::Tuple => Ok(Value::Tuple(values)),
            AggregateKind::Array => Ok(Value::Array(values)),
        }
    }

    /// Execute a range construction
    fn execute_range(
        &self,
        start: Value,
        end: Value,
        inclusive: bool,
        _ty: &Ty,
    ) -> Result<Value, ExecutionError> {
        Ok(Value::Range { start: Box::new(start), end: Box::new(end), inclusive })
    }

    /// Execute a field projection
    ///
    /// The MIR `Rvalue::Field` carries a `Ty` for the projected result, but projection
    /// here is resolved structurally against the runtime `Value` shape, so no type
    /// parameter is required.
    fn execute_field_projection(
        &self,
        base: Value,
        field: &str,
        place: &Place,
    ) -> Result<Value, ExecutionError> {
        match base {
            Value::Tuple(values) => {
                let index =
                    field.parse::<usize>().map_err(|_| ExecutionError::InvalidProjection {
                        place: place.clone(),
                        message: format!("Invalid tuple field index '{}'", field),
                    })?;
                values.get(index).cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!(
                        "Tuple field index {} out of range for tuple of length {}",
                        index,
                        values.len()
                    ),
                })
            }
            Value::Struct { name, fields } => {
                fields.get(field).cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Field '{}' not found in struct '{}'", field, name),
                })
            }
            Value::EnumVariant { enum_name: _, variant, fields } => {
                // For enum variants, we assume the field index corresponds to the operand position
                // This is a simplification; a full implementation would need proper enum layout
                let field_index =
                    field.parse::<usize>().map_err(|_| ExecutionError::InvalidProjection {
                        place: place.clone(),
                        message: format!(
                            "Invalid field index '{}' in enum variant '{}'",
                            field, variant
                        ),
                    })?;
                fields.get(field_index).cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!(
                        "Field index {} out of range in enum variant '{}'",
                        field_index, variant
                    ),
                })
            }
            _ => Err(ExecutionError::InvalidProjection {
                place: place.clone(),
                message: format!("Cannot project field '{}' from non-struct value", field),
            }),
        }
    }

    /// Execute an index projection
    ///
    /// Index and constant-index projections are bounds-checked against the runtime
    /// container, not against a static type, so no type parameter is required.
    ///
    /// The MIR index is a signed integer. A negative index must be rejected as
    /// out of range in its own right rather than being cast to `usize` first,
    /// which would wrap to a huge offset and report a nonsensical bound.
    fn execute_index_projection(
        &self,
        base: Value,
        index: Value,
        place: &Place,
    ) -> Result<Value, ExecutionError> {
        match (base, index) {
            (Value::Tuple(elements), Value::Int(idx)) => {
                let len = elements.len();
                let slot = usize::try_from(idx).ok().and_then(|i| elements.get(i));
                slot.cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Tuple index {} out of range for length {}", idx, len),
                })
            }
            (Value::Array(elements), Value::Int(idx)) => {
                let len = elements.len();
                let slot = usize::try_from(idx).ok().and_then(|i| elements.get(i));
                slot.cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Array index {} out of range for length {}", idx, len),
                })
            }
            (Value::String(s), Value::Int(idx)) => {
                let len = s.chars().count();
                let ch = usize::try_from(idx).ok().and_then(|i| s.chars().nth(i));
                ch.map(Value::Char).ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("String index {} out of range for length {}", idx, len),
                })
            }
            _ => Err(ExecutionError::InvalidProjection {
                place: place.clone(),
                message: "Cannot index non-array/tuple/string value".to_string(),
            }),
        }
    }

    /// Get the value at a place
    fn get_place_value(
        &self,
        place: &Place,
        _function: Rc<MirFunction>,
    ) -> Result<Value, ExecutionError> {
        self.get_place_value_at_frame(self.call_stack.len(), place)
    }

    fn frame_locals(&self, frame: usize) -> Result<&HashMap<Local, Value>, ExecutionError> {
        if frame == self.call_stack.len() {
            return Ok(&self.locals);
        }
        self.call_stack.get(frame).map(|call| &call.caller_locals).ok_or_else(|| {
            ExecutionError::MemoryAccessError {
                message: format!("reference owner frame {} is no longer active", frame),
            }
        })
    }

    fn get_place_value_at_frame(
        &self,
        frame: usize,
        place: &Place,
    ) -> Result<Value, ExecutionError> {
        let mut current = self
            .frame_locals(frame)?
            .get(&place.local)
            .ok_or_else(|| ExecutionError::MemoryAccessError {
                message: format!("Local {:?} not found in frame {}", place.local, frame),
            })?
            .clone();

        let mut projections = place.projections.as_slice();
        while !projections.is_empty() {
            match &projections[0] {
                Projection::Deref => match current {
                    Value::Reference(reference) => {
                        let mut target = reference.place.clone();
                        target.projections.extend_from_slice(&projections[1..]);
                        return self.get_place_value_at_frame(reference.frame, &target);
                    }
                    _ => {
                        return Err(ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: "cannot dereference a non-reference value".to_string(),
                        })
                    }
                },
                projection => {
                    current = self.apply_projection_in_frame(current, projection, frame, place)?;
                    projections = &projections[1..];
                }
            }
        }

        if current == Value::Uninit {
            return Err(ExecutionError::MemoryAccessError {
                message: format!("read of uninitialized place {}", place),
            });
        }
        Ok(current)
    }

    fn apply_projection_in_frame(
        &self,
        base: Value,
        projection: &Projection,
        frame: usize,
        place: &Place,
    ) -> Result<Value, ExecutionError> {
        match projection {
            Projection::Field(field_name) => self.execute_field_projection(base, field_name, place),
            Projection::ConstantIndex(index) => {
                self.execute_constant_index_projection(base, *index, place)
            }
            Projection::Index(index_local) => {
                let index_value = self
                    .frame_locals(frame)?
                    .get(index_local)
                    .ok_or_else(|| ExecutionError::MemoryAccessError {
                        message: format!(
                            "Index local {:?} not found in frame {}",
                            index_local, frame
                        ),
                    })?
                    .clone();
                self.execute_index_projection(base, index_value, place)
            }
            Projection::Deref => unreachable!("deref is handled by get_place_value_at_frame"),
        }
    }

    /// Assign a value to a place while preserving unrelated aggregate members.
    fn assign_place(&mut self, place: &Place, value: Value) -> Result<(), ExecutionError> {
        self.assign_place_at_frame(self.call_stack.len(), place, value)
    }

    fn assign_place_at_frame(
        &mut self,
        frame: usize,
        place: &Place,
        value: Value,
    ) -> Result<(), ExecutionError> {
        if place.projections.first() == Some(&Projection::Deref) {
            let reference = match self.frame_locals(frame)?.get(&place.local).cloned() {
                Some(Value::Reference(reference)) => reference,
                Some(other) => {
                    return Err(ExecutionError::InvalidProjection {
                        place: place.clone(),
                        message: format!("cannot dereference {:?}", other),
                    })
                }
                None => {
                    return Err(ExecutionError::MemoryAccessError {
                        message: format!("Local {:?} not found in frame {}", place.local, frame),
                    })
                }
            };
            if !reference.mutable {
                return Err(ExecutionError::MemoryAccessError {
                    message: format!("write through shared reference {} is forbidden", place),
                });
            }
            let mut target = reference.place.clone();
            target.projections.extend_from_slice(&place.projections[1..]);
            return self.assign_place_at_frame(reference.frame, &target, value);
        }

        let mut index_values = HashMap::new();
        for projection in &place.projections {
            if let Projection::Index(index_local) = projection {
                let index_value =
                    self.frame_locals(frame)?.get(index_local).cloned().ok_or_else(|| {
                        ExecutionError::MemoryAccessError {
                            message: format!(
                                "Index local {:?} not found in frame {}",
                                index_local, frame
                            ),
                        }
                    })?;
                index_values.insert(*index_local, index_value);
            }
        }

        if place.projections.is_empty() {
            if frame == self.call_stack.len() {
                self.locals.insert(place.local, value);
            } else if let Some(call) = self.call_stack.get_mut(frame) {
                call.caller_locals.insert(place.local, value);
            } else {
                return Err(ExecutionError::MemoryAccessError {
                    message: format!("Local {:?} not found in frame {}", place.local, frame),
                });
            }
            return Ok(());
        }

        let root = if frame == self.call_stack.len() {
            self.locals.get_mut(&place.local)
        } else {
            self.call_stack.get_mut(frame).and_then(|call| call.caller_locals.get_mut(&place.local))
        }
        .ok_or_else(|| ExecutionError::MemoryAccessError {
            message: format!("Local {:?} not found in frame {}", place.local, frame),
        })?;

        Self::assign_projected_value(root, &place.projections, value, &index_values, place)
    }

    fn assign_projected_value(
        base: &mut Value,
        projections: &[Projection],
        value: Value,
        index_values: &HashMap<Local, Value>,
        place: &Place,
    ) -> Result<(), ExecutionError> {
        if projections.is_empty() {
            *base = value;
            return Ok(());
        }

        match &projections[0] {
            Projection::Field(field) => match base {
                Value::Struct { fields, .. } => {
                    let child =
                        fields.get_mut(field).ok_or_else(|| ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: format!("Field '{}' does not exist", field),
                        })?;
                    Self::assign_projected_value(
                        child,
                        &projections[1..],
                        value,
                        index_values,
                        place,
                    )
                }
                Value::EnumVariant { fields, .. } => {
                    let index =
                        field.parse::<usize>().map_err(|_| ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: format!("Enum field '{}' is not an ordinal", field),
                        })?;
                    let child =
                        fields.get_mut(index).ok_or_else(|| ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: format!("Enum field index {} is out of range", index),
                        })?;
                    Self::assign_projected_value(
                        child,
                        &projections[1..],
                        value,
                        index_values,
                        place,
                    )
                }
                _ => Err(ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Cannot project field '{}' from {:?}", field, base),
                }),
            },
            Projection::ConstantIndex(index) => match base {
                Value::Tuple(elements) | Value::Array(elements) => {
                    let child = elements.get_mut(*index).ok_or_else(|| {
                        ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: format!("Index {} is out of range", index),
                        }
                    })?;
                    Self::assign_projected_value(
                        child,
                        &projections[1..],
                        value,
                        index_values,
                        place,
                    )
                }
                _ => Err(ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Cannot apply constant index to {:?}", base),
                }),
            },
            Projection::Index(index_local) => {
                let index = match index_values.get(index_local) {
                    Some(Value::Int(value)) => {
                        usize::try_from(*value).map_err(|_| ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: format!("Negative array index {} is invalid", value),
                        })?
                    }
                    Some(other) => {
                        return Err(ExecutionError::InvalidProjection {
                            place: place.clone(),
                            message: format!("Array index must be Int, got {:?}", other),
                        });
                    }
                    None => {
                        return Err(ExecutionError::MemoryAccessError {
                            message: format!("Index local {:?} not available", index_local),
                        });
                    }
                };
                match base {
                    Value::Array(elements) | Value::Tuple(elements) => {
                        let child = elements.get_mut(index).ok_or_else(|| {
                            ExecutionError::InvalidProjection {
                                place: place.clone(),
                                message: format!("Index {} is out of range", index),
                            }
                        })?;
                        Self::assign_projected_value(
                            child,
                            &projections[1..],
                            value,
                            index_values,
                            place,
                        )
                    }
                    _ => Err(ExecutionError::InvalidProjection {
                        place: place.clone(),
                        message: format!("Cannot apply runtime index to {:?}", base),
                    }),
                }
            }
            Projection::Deref => Err(ExecutionError::InvalidProjection {
                place: place.clone(),
                message: "Deref projection requires a valid reference allocation".to_string(),
            }),
        }
    }

    /// Apply a projection to a value
    /// Execute a constant index projection
    fn execute_constant_index_projection(
        &self,
        base: Value,
        index: usize,
        place: &Place,
    ) -> Result<Value, ExecutionError> {
        match base {
            Value::Tuple(elements) => {
                elements.get(index).cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Tuple index {} out of range", index),
                })
            }
            Value::Array(elements) => {
                elements.get(index).cloned().ok_or_else(|| ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("Array index {} out of range", index),
                })
            }
            Value::String(s) => s.chars().nth(index).map(Value::Char).ok_or_else(|| {
                ExecutionError::InvalidProjection {
                    place: place.clone(),
                    message: format!("String index {} out of range", index),
                }
            }),
            _ => Err(ExecutionError::InvalidProjection {
                place: place.clone(),
                message: format!(
                    "Cannot apply constant index to non-array/tuple/string value: {:?}",
                    base
                ),
            }),
        }
    }

    /// Invalidate a place after a move/drop without destroying unrelated
    /// aggregate members.
    fn invalidate_place(&mut self, place: &Place) {
        if place.projections.is_empty() {
            self.locals.insert(place.local, Value::Uninit);
            return;
        }

        let mut index_values = HashMap::new();
        for projection in &place.projections {
            if let Projection::Index(index_local) = projection {
                if let Some(value) = self.locals.get(index_local).cloned() {
                    index_values.insert(*index_local, value);
                } else {
                    return;
                }
            }
        }

        if let Some(root) = self.locals.get_mut(&place.local) {
            let _ = Self::assign_projected_value(
                root,
                &place.projections,
                Value::Uninit,
                &index_values,
                place,
            );
        } else {
            self.diagnostics.push(Diagnostic {
                level: DiagnosticLevel::Error,
                message: format!("cannot invalidate missing local {:?}", place.local),
                location: Some(SourceLocation {
                    block: self.current_block.unwrap_or(BasicBlock::from(0)),
                    statement_index: None,
                }),
            });
        }
    }

    /// Execute an assumption
    fn execute_assumption(
        &mut self,
        _assumption: &Assumption,
        _function: Rc<MirFunction>,
    ) -> Result<(), ExecutionError> {
        // `Assumption` currently carries no payload. Recording that one was
        // reached keeps the statement observable in the diagnostic log instead
        // of being absorbed by a silent catch-all.
        self.diagnostics.push(Diagnostic {
            level: DiagnosticLevel::Note,
            message: "Verifier assumption encountered".to_string(),
            location: Some(SourceLocation {
                block: self.current_block.unwrap_or(BasicBlock::from(0)),
                statement_index: None,
            }),
        });
        Ok(())
    }

    /// Execute a drop operation.
    ///
    /// Dropping is a semantic invalidation. Aggregate members are recursively
    /// finalized before the containing place is invalidated. References are
    /// non-owning views and therefore never deallocate their referents.
    fn execute_drop(
        &mut self,
        place: &Place,
        function: Rc<MirFunction>,
    ) -> Result<(), ExecutionError> {
        let value = self.get_place_value(place, function)?;
        self.drop_value(value)?;
        self.invalidate_place(place);
        Ok(())
    }

    fn drop_value(&mut self, value: Value) -> Result<(), ExecutionError> {
        match value {
            Value::Array(elements) | Value::Tuple(elements) => {
                for element in elements {
                    if element != Value::Uninit {
                        self.drop_value(element)?;
                    }
                }
            }
            Value::Struct { fields, .. } => {
                for (_, field) in fields {
                    if field != Value::Uninit {
                        self.drop_value(field)?;
                    }
                }
            }
            Value::EnumVariant { fields, .. } => {
                for field in fields {
                    if field != Value::Uninit {
                        self.drop_value(field)?;
                    }
                }
            }
            Value::Reference(_) => {}
            Value::Range { start, end, .. } => {
                if *start != Value::Uninit {
                    self.drop_value(*start)?;
                }
                if *end != Value::Uninit {
                    self.drop_value(*end)?;
                }
            }
            Value::FunctionRef(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Bool(_)
            | Value::Char(_)
            | Value::Byte(_)
            | Value::String(_)
            | Value::Unit
            | Value::Uninit => {}
        }
        Ok(())
    }

    /// Execute a bounds check
    fn execute_bounds_check(
        &mut self,
        index_local: Local,
        length: usize,
        _function: Rc<MirFunction>,
    ) -> Result<(), ExecutionError> {
        // Copy the index out before any fallible handling so that reporting a
        // diagnostic never borrows `self` while a `self.locals` borrow is live.
        let index = match self.locals.get(&index_local).cloned() {
            Some(index) => index,
            None => {
                self.add_diagnostic(
                    DiagnosticLevel::Error,
                    format!("Index local {:?} not found for bounds check", index_local),
                    Some(SourceLocation {
                        block: self.current_block.unwrap_or(BasicBlock::from(0)),
                        statement_index: None,
                    }),
                );
                return Err(ExecutionError::BoundsCheckFailed { index: -1, length });
            }
        };

        let index_val = match index {
            Value::Int(i) => i,
            _ => {
                self.add_diagnostic(
                    DiagnosticLevel::Error,
                    format!("Index must be integer, got {:?}", index),
                    Some(SourceLocation {
                        block: self.current_block.unwrap_or(BasicBlock::from(0)),
                        statement_index: None,
                    }),
                );
                return Err(ExecutionError::BoundsCheckFailed { index: -1, length });
            }
        };

        if index_val < 0 {
            self.add_diagnostic(
                DiagnosticLevel::Error,
                format!("Negative index {} in bounds check", index_val),
                Some(SourceLocation {
                    block: self.current_block.unwrap_or(BasicBlock::from(0)),
                    statement_index: None,
                }),
            );
            return Err(ExecutionError::BoundsCheckFailed { index: index_val, length });
        }

        if index_val as usize >= length {
            self.add_diagnostic(
                DiagnosticLevel::Error,
                format!("Index {} out of bounds for length {}", index_val, length),
                Some(SourceLocation {
                    block: self.current_block.unwrap_or(BasicBlock::from(0)),
                    statement_index: None,
                }),
            );
            return Err(ExecutionError::BoundsCheckFailed { index: index_val, length });
        }

        // Add diagnostic for successful bounds check
        self.add_diagnostic(
            DiagnosticLevel::Note,
            format!("Bounds check passed: index {} < length {}", index_val, length),
            Some(SourceLocation {
                block: self.current_block.unwrap_or(BasicBlock::from(0)),
                statement_index: None,
            }),
        );

        Ok(())
    }

    /// Execute a function call
    fn execute_call(
        &mut self,
        func: &Value,
        args: &[Value],
        caller_function: Rc<MirFunction>,
    ) -> Result<Value, ExecutionError> {
        match func {
            Value::FunctionRef(name) => {
                // Handle built-in functions
                match name.as_str() {
                    "print" => {
                        // Print function - just return unit for now
                        for arg in args {
                            println!("{}", self.value_to_string(arg));
                        }
                        Ok(Value::Unit)
                    }
                    "assert" => {
                        // Assert function
                        if let Some(Value::Bool(condition)) = args.first() {
                            if !condition {
                                self.add_diagnostic(
                                    DiagnosticLevel::Error,
                                    "Assertion failed".to_string(),
                                    Some(SourceLocation {
                                        block: self.current_block.unwrap_or(BasicBlock::from(0)),
                                        statement_index: None,
                                    }),
                                );
                                return Err(ExecutionError::ControlFlowError {
                                    message: "Assertion failed".to_string(),
                                });
                            }
                            Ok(Value::Unit)
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "Assert requires a boolean condition".to_string(),
                            })
                        }
                    }
                    "alloc" => {
                        // Memory allocation function
                        if args.len() == 2 {
                            if let (Value::Int(size), Value::Int(align)) = (&args[0], &args[1]) {
                                if *size < 0 {
                                    return Err(ExecutionError::MemoryAccessError {
                                        message: format!(
                                            "alloc size must be non-negative, got {size}"
                                        ),
                                    });
                                }
                                if *align <= 0 || (*align as u64).count_ones() != 1 {
                                    return Err(ExecutionError::MemoryAccessError {
                                        message: format!(
                                            "alloc alignment must be a positive power of two, got {align}"
                                        ),
                                    });
                                }
                                let size = usize::try_from(*size).map_err(|_| {
                                    ExecutionError::MemoryAccessError {
                                        message: format!(
                                            "alloc size does not fit host usize: {size}"
                                        ),
                                    }
                                })?;
                                let align = u32::try_from(*align).map_err(|_| {
                                    ExecutionError::MemoryAccessError {
                                        message: format!(
                                            "alloc alignment does not fit u32: {align}"
                                        ),
                                    }
                                })?;
                                let alloc_id =
                                    self.memory.allocate(size, align, true).map_err(|e| {
                                        ExecutionError::MemoryAccessError { message: e }
                                    })?;
                                Ok(Value::Int(i64::try_from(alloc_id).map_err(|_| {
                                    ExecutionError::MemoryAccessError {
                                        message: "allocation handle does not fit machine integer"
                                            .to_string(),
                                    }
                                })?))
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message: "alloc requires size and align as integers"
                                        .to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "alloc requires exactly 2 arguments (size, align)"
                                    .to_string(),
                            })
                        }
                    }
                    "dealloc" => {
                        // Memory deallocation function
                        if args.len() == 1 {
                            if let Value::Int(alloc_id) = &args[0] {
                                let alloc_id = u64::try_from(*alloc_id).map_err(|_| {
                                    ExecutionError::MemoryAccessError {
                                        message: format!(
                                            "dealloc requires a non-negative allocation handle, got {alloc_id}"
                                        ),
                                    }
                                })?;
                                match self.memory.deallocate(alloc_id) {
                                    Ok(_) => Ok(Value::Unit),
                                    Err(e) => Err(ExecutionError::MemoryAccessError {
                                        message: format!("dealloc failed: {}", e),
                                    }),
                                }
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message: "dealloc requires allocation ID as integer"
                                        .to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "dealloc requires exactly 1 argument (alloc_id)"
                                    .to_string(),
                            })
                        }
                    }
                    "input_len" => {
                        // Returns the number of source bytes available to the
                        // running program. No arguments, pure effect.
                        if args.is_empty() {
                            Ok(Value::Int(self.source_bytes.len() as i64))
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "input_len takes no arguments".to_string(),
                            })
                        }
                    }
                    "input_byte" => {
                        // Returns the byte at the given source index as an i64,
                        // or 0 when the index is out of bounds. Pure effect.
                        if args.len() == 1 {
                            if let Value::Int(idx) = &args[0] {
                                let Ok(idx) = usize::try_from(*idx) else {
                                    return Err(ExecutionError::InvalidFunctionCall {
                                        function: name.clone(),
                                        message: "input_byte index must be a non-negative integer"
                                            .to_string(),
                                    });
                                };
                                let byte = self.source_bytes.get(idx).copied().unwrap_or(0);
                                Ok(Value::Int(i64::from(byte)))
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message: "input_byte requires an integer index".to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "input_byte requires exactly 1 argument (index)"
                                    .to_string(),
                            })
                        }
                    }
                    "input_i64" => {
                        // Reads 8 little-endian bytes at the given source index
                        // and returns them as an i64, or 0 when fewer than 8
                        // bytes remain. Pure effect. Enables chaining multi-byte
                        // values (e.g. parser output hashes) between self-hosted
                        // components through the driver's --source-bytes override.
                        if args.len() == 1 {
                            if let Value::Int(idx) = &args[0] {
                                let Ok(idx) = usize::try_from(*idx) else {
                                    return Err(ExecutionError::InvalidFunctionCall {
                                        function: name.clone(),
                                        message: "input_i64 index must be a non-negative integer"
                                            .to_string(),
                                    });
                                };
                                let value = if idx
                                    .checked_add(8)
                                    .is_none_or(|end| end > self.source_bytes.len())
                                {
                                    0
                                } else {
                                    let bytes: [u8; 8] = self.source_bytes[idx..idx + 8]
                                        .try_into()
                                        .expect("slice length is exactly 8");
                                    i64::from_le_bytes(bytes)
                                };
                                Ok(Value::Int(value))
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message: "input_i64 requires an integer index".to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "input_i64 requires exactly 1 argument (index)"
                                    .to_string(),
                            })
                        }
                    }
                    "read_file_len" => {
                        // Returns the number of bytes in the file at `path`,
                        // or -1 if the file cannot be read. Pure effect.
                        if args.len() == 1 {
                            if let Value::String(path) = &args[0] {
                                match fs::metadata(Path::new(path)) {
                                    Ok(metadata) => Ok(Value::Int(metadata.len() as i64)),
                                    Err(_) => Ok(Value::Int(-1)),
                                }
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message: "read_file_len requires a string path".to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "read_file_len requires exactly 1 argument (path)"
                                    .to_string(),
                            })
                        }
                    }
                    "read_file_byte" => {
                        // Returns the byte at the given index in the file at `path`,
                        // or 0 if the file cannot be read or the index is out of bounds.
                        // Pure effect.
                        if args.len() == 2 {
                            if let (Value::String(path), Value::Int(idx)) = (&args[0], &args[1]) {
                                let Ok(idx) = usize::try_from(*idx) else {
                                    return Err(ExecutionError::InvalidFunctionCall {
                                        function: name.clone(),
                                        message:
                                            "read_file_byte index must be a non-negative integer"
                                                .to_string(),
                                    });
                                };
                                match fs::read(Path::new(path)) {
                                    Ok(bytes) => Ok(Value::Int(i64::from(
                                        bytes.get(idx).copied().unwrap_or(0),
                                    ))),
                                    Err(_) => Ok(Value::Int(0)),
                                }
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message:
                                        "read_file_byte requires a string path and an integer index"
                                            .to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message:
                                    "read_file_byte requires exactly 2 arguments (path, index)"
                                        .to_string(),
                            })
                        }
                    }
                    "print_int" => {
                        // Print an integer value to stdout, followed by a newline.
                        // Pure effect (host I/O but no source-level effect row).
                        if args.len() == 1 {
                            if let Value::Int(value) = &args[0] {
                                println!("{}", value);
                                Ok(Value::Int(*value))
                            } else {
                                Err(ExecutionError::InvalidFunctionCall {
                                    function: name.clone(),
                                    message: "print_int requires an integer value".to_string(),
                                })
                            }
                        } else {
                            Err(ExecutionError::InvalidFunctionCall {
                                function: name.clone(),
                                message: "print_int requires exactly 1 argument (value)"
                                    .to_string(),
                            })
                        }
                    }
                    _ => {
                        // User-defined function
                        self.execute_function_with_stack(name, args, caller_function)
                    }
                }
            }
            _ => Err(ExecutionError::InvalidFunctionCall {
                function: "unknown".to_string(),
                message: "Cannot call non-function value".to_string(),
            }),
        }
    }

    /// Execute a function with proper call stack management
    fn execute_function_with_stack(
        &mut self,
        name: &str,
        args: &[Value],
        caller_function: Rc<MirFunction>,
    ) -> Result<Value, ExecutionError> {
        // Find the function in the program
        let function = self.program.functions.iter().find(|f| f.name == name).ok_or_else(|| {
            ExecutionError::InvalidFunctionCall {
                function: name.to_string(),
                message: "Function not found".to_string(),
            }
        })?;

        // Create a copy of the function for execution
        let function_rc = Rc::new(function.clone());

        // Push current state to call stack
        let caller_locals = self.locals.clone();
        let return_place = Place::local(function.return_place);

        self.call_stack.push(CallFrame {
            function_name: caller_function.name.clone(),
            return_place: Some(return_place),
            return_block: self.current_block.unwrap_or(BasicBlock::from(0)),
            caller_locals,
        });

        // Initialize locals with arguments
        self.locals.clear();
        for (i, arg) in args.iter().enumerate() {
            let local =
                function.params.get(i).ok_or_else(|| ExecutionError::InvalidFunctionCall {
                    function: name.to_string(),
                    message: format!(
                        "Argument count mismatch: expected {}, got {}",
                        function.params.len(),
                        i + 1
                    ),
                })?;
            self.locals.insert(*local, arg.clone());
        }

        // Initialize return place
        self.locals.insert(function.return_place, Value::Uninit);

        // Start execution from the first basic block
        if function.body.blocks.is_empty() {
            self.call_stack.pop();
            return Err(ExecutionError::ControlFlowError {
                message: "Function has no basic blocks".to_string(),
            });
        }

        self.current_function = Some(function_rc.clone());
        self.current_block = Some(BasicBlock::from(0));

        // Execute the function
        let result = self.execute_function_body(function_rc);

        // Restore caller state
        if let Some(call_frame) = self.call_stack.pop() {
            self.locals = call_frame.caller_locals;
            self.current_block = Some(call_frame.return_block);
        } else {
            self.locals.clear();
            self.current_block = None;
        }

        self.current_function = None;

        result
    }

    /// Convert a value to a string for display
    fn value_to_string(&self, value: &Value) -> String {
        match value {
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Char(c) => c.to_string(),
            Value::Byte(b) => b.to_string(),
            Value::String(s) => s.clone(),
            Value::Unit => "()".to_string(),
            Value::Tuple(elements) => {
                format!(
                    "({})",
                    elements.iter().map(|e| self.value_to_string(e)).collect::<Vec<_>>().join(", ")
                )
            }
            Value::Array(elements) => {
                format!(
                    "[{}]",
                    elements.iter().map(|e| self.value_to_string(e)).collect::<Vec<_>>().join(", ")
                )
            }
            Value::Reference(_) => "&ref".to_string(),
            Value::FunctionRef(name) => format!("fn {}", name),
            Value::EnumVariant { enum_name, variant, fields } => {
                format!(
                    "{}::{}({})",
                    enum_name,
                    variant,
                    fields.iter().map(|e| self.value_to_string(e)).collect::<Vec<_>>().join(", ")
                )
            }
            Value::Struct { name, fields } => {
                let field_strs: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, self.value_to_string(v)))
                    .collect();
                format!("{} {{ {} }}", name, field_strs.join(", "))
            }
            Value::Range { start, end, inclusive } => {
                let op = if *inclusive { "..=" } else { ".." };
                format!("{}{}{}", self.value_to_string(start), op, self.value_to_string(end))
            }
            Value::Uninit => "uninit".to_string(),
        }
    }

    /// Get the current diagnostics
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Get the effect row accumulated by the current execution context.
    ///
    /// The interpreter starts from `EffectRow::pure()` and grows it as
    /// effectful operations are discharged, so this reports what execution
    /// actually performed rather than what was merely expected.
    pub fn effects(&self) -> &EffectRow {
        &self.effects
    }

    /// Get the capabilities available to the current execution.
    pub fn capabilities(&self) -> &CapabilityContext {
        &self.capabilities
    }

    /// Whether an allocation handle still refers to live memory.
    ///
    /// The `Memory` state itself stays private to the interpreter; this exposes
    /// only the query needed to observe that a builtin `alloc` really produced
    /// storage and that a builtin `dealloc` really released it.
    pub fn allocation_is_live(&self, id: u64) -> bool {
        self.memory.allocation_exists(id)
    }

    /// Clear diagnostics
    pub fn clear_diagnostics(&mut self) {
        self.diagnostics.clear();
    }

    /// Add a diagnostic to the diagnostic list
    fn add_diagnostic(
        &mut self,
        level: DiagnosticLevel,
        message: String,
        location: Option<SourceLocation>,
    ) {
        self.diagnostics.push(Diagnostic { level, message, location });
    }

    /// Get the current diagnostics and clear them
    pub fn take_diagnostics(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.diagnostics)
    }
}

/// Control flow from executing a terminator
#[derive(Debug, Clone, PartialEq)]
pub enum ControlFlow {
    /// Continue execution to the specified basic block
    Next(BasicBlock),
    /// Return from the function with the specified value
    Return(Value),
    /// Unreachable code was encountered
    Unreachable,
}

/// Memory management for the abstract machine
#[derive(Debug, Clone)]
pub struct Memory {
    allocations: HashMap<u64, Allocation>,
    next_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Allocation {
    bytes: Vec<u8>,
    initialized: Vec<bool>,
    align: u32,
    mutable: bool,
}

impl Default for Memory {
    fn default() -> Self {
        Self { allocations: HashMap::new(), next_id: 1 }
    }
}

impl Memory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allocate(&mut self, size: usize, align: u32, mutable: bool) -> Result<u64, String> {
        if align == 0 || !align.is_power_of_two() {
            return Err(format!(
                "allocation alignment must be a positive power of two, got {align}"
            ));
        }

        let id = self.next_id;
        if id == 0 || id > i64::MAX as u64 {
            return Err("allocation identifier space exhausted".to_string());
        }

        // Reserve the allocation-table entry as well as both backing buffers.
        // Once this succeeds, inserting the prepared allocation does not need
        // to grow the table after its payload has been allocated.
        self.allocations.try_reserve(1).map_err(|_| {
            "allocation failed: unable to reserve allocation-table entry".to_string()
        })?;

        // Reserve both backing buffers fallibly before publishing the
        // allocation or consuming its handle. Host allocation failure must
        // become an abstract-machine memory error rather than a panic/abort.
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| format!("allocation failed: unable to reserve {size} bytes of storage"))?;
        bytes.resize(size, 0);

        let mut initialized = Vec::new();
        initialized.try_reserve_exact(size).map_err(|_| {
            format!("allocation failed: unable to reserve {size} initialization bytes")
        })?;
        initialized.resize(size, false);

        let next_id =
            id.checked_add(1).ok_or_else(|| "allocation identifier space exhausted".to_string())?;
        let alloc = Allocation { bytes, initialized, align, mutable };
        self.allocations.insert(id, alloc);
        self.next_id = next_id;
        Ok(id)
    }

    pub fn read(&self, id: u64, offset: usize, size: usize) -> Result<&[u8], String> {
        let alloc = self
            .allocations
            .get(&id)
            .ok_or("Invalid pointer provenance: dangling allocation ID".to_string())?;
        let end = offset.checked_add(size).ok_or("Out of bounds read trap".to_string())?;
        if end > alloc.bytes.len() {
            return Err("Out of bounds read trap".to_string());
        }
        for i in offset..end {
            if !alloc.initialized[i] {
                return Err("Read from uninitialized memory trap".to_string());
            }
        }
        Ok(&alloc.bytes[offset..end])
    }

    pub fn write(&mut self, id: u64, offset: usize, data: &[u8]) -> Result<(), String> {
        let alloc = self
            .allocations
            .get_mut(&id)
            .ok_or("Invalid pointer provenance: dangling allocation ID".to_string())?;
        if !alloc.mutable {
            return Err("Write to immutable memory trap".to_string());
        }
        let end = offset.checked_add(data.len()).ok_or("Out of bounds write trap".to_string())?;
        if end > alloc.bytes.len() {
            return Err("Out of bounds write trap".to_string());
        }
        for (i, &byte) in data.iter().enumerate() {
            alloc.bytes[offset + i] = byte;
            alloc.initialized[offset + i] = true;
        }
        Ok(())
    }

    /// Check if an allocation exists
    pub fn allocation_exists(&self, id: u64) -> bool {
        self.allocations.contains_key(&id)
    }

    /// Deallocate an allocation
    pub fn deallocate(&mut self, id: u64) -> Result<(), String> {
        if !self.allocations.contains_key(&id) {
            return Err("Cannot deallocate non-existent allocation".to_string());
        }
        self.allocations.remove(&id);
        Ok(())
    }

    /// Get allocation info
    pub fn get_allocation_info(&self, id: u64) -> Option<(usize, u32, bool)> {
        self.allocations.get(&id).map(|alloc| (alloc.bytes.len(), alloc.align, alloc.mutable))
    }

    /// Check if memory is initialized at a specific location
    pub fn is_initialized(&self, id: u64, offset: usize) -> Result<bool, String> {
        let alloc = self.allocations.get(&id).ok_or("Invalid pointer provenance".to_string())?;
        if offset >= alloc.bytes.len() {
            return Err("Offset out of bounds".to_string());
        }
        Ok(alloc.initialized[offset])
    }
}
