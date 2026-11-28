pub(crate) mod ast;
pub(crate) mod config;
pub(crate) mod eval;
mod fast_eval;
pub mod pratt;
pub mod range;
#[cfg(feature = "compiled-vm")]
pub(crate) mod vm;

pub(crate) use config::EvalSettings;
pub use pratt::MAX_RECURSION_DEPTH;

use std::collections::HashMap;

use crate::{
    TokenRegistry, UnitRegistry,
    evaluation::{
        parser::{
            ast::{Buffers, Located},
            eval::Evaluator,
            pratt::Parser,
        },
        tokenizer::lexer::{LexOptions, lex},
    },
    units::eval_result::EvalResult,
};

/// A parsed expression, ready to be evaluated (possibly many times).
#[derive(Debug, Clone)]
pub(crate) struct Compiled {
    ast: ast::Ast,
    root: ast::NodeId,
    /// Optional flat bytecode program built for persistent [`crate::Expr`] instances.
    #[cfg(feature = "compiled-vm")]
    vm: Option<vm::Bytecode>,
    /// The expression contains an explicit `in`/`to`/`as` conversion.
    explicit_conversion: bool,
    /// True only when lexing depended on the wall clock (`today`, `now`, `3pm`, yearless dates),
    /// so fixed date literals (`2026-08-07 + x days`) stay compiled.
    pub depends_on_clock: bool,
    /// Names whose reading depended on whether they were variables, and whether they were
    /// (recorded only when compiling with `record_lookups`).
    pub variable_lookups: Box<[(Box<str>, bool)]>,
}

/// Lexes and parses `input`. A "now" needed while lexing date literals is resolved through
/// `lazy_now` (when no anchor is configured), so the caller can evaluate with the same instant.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compile(
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    input: &str,
    config: EvalSettings<'_>,
    #[cfg(feature = "date")] lazy_now: &std::cell::OnceCell<crate::Date>,
    record_lookups: bool,
) -> Result<Compiled, Located> {
    let mut buffers = Buffers::take();
    let compiled = compile_with(
        &mut buffers,
        token_registry,
        unit_registry,
        variables,
        input,
        config,
        #[cfg(feature = "date")]
        lazy_now,
        record_lookups,
    );
    buffers.recycle();
    // The tree outlives this call, so don't keep spare capacity from the buffer pool,
    // and lower it to flat bytecode for fast repeated evaluation.
    compiled.map(|mut compiled| {
        compiled.ast.shrink_to_fit();
        #[cfg(feature = "compiled-vm")]
        {
            compiled.vm = vm::Bytecode::compile(&compiled.ast, compiled.root);
        }
        compiled
    })
}

/// Lexes `input` using scratch buffers from `buffers`.
#[allow(clippy::too_many_arguments)]
fn lex_with<'a>(
    buffers: &mut Buffers,
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    input: &'a str,
    config: EvalSettings<'_>,
    #[cfg(feature = "date")] lazy_now: &std::cell::OnceCell<crate::Date>,
    lookups: Option<&mut Vec<(&'a str, bool)>>,
) -> Result<crate::evaluation::tokenizer::lexer::Lexed<'a>, Located> {
    #[cfg(feature = "date")]
    let adjusted_anchor = match (config.anchor_date, config.default_timezone) {
        (Some(anchor), Some(tz)) if anchor.timezone.as_ref() != Some(tz) => {
            Some(crate::Date::reference_now(Some(anchor), Some(tz)))
        }
        _ => None,
    };
    lex(
        buffers.lexed(),
        token_registry,
        unit_registry,
        variables,
        input,
        LexOptions {
            implicit_multiplication: config.implicit_multiplication,
            number_scales: config.number_scales,
            #[cfg(feature = "date")]
            anchor_date: adjusted_anchor.as_ref().or(config.anchor_date),
            #[cfg(feature = "date")]
            lazy_now: Some((lazy_now, config.default_timezone)),
            #[cfg(feature = "date")]
            date_month_first: config.date_format == crate::DateFormat::MMDDYYYY,
            #[cfg(not(feature = "date"))]
            _marker: std::marker::PhantomData,
        },
        lookups,
    )
    .map_err(|(error, span)| Located::from_error_at(error, span))
}

/// Parses an already-lexed token stream into a [`Compiled`] expression, returning the lexed
/// buffers to `buffers`.
#[allow(clippy::too_many_arguments)]
fn parse_lexed<'a>(
    buffers: &mut Buffers,
    mut lexed: crate::evaluation::tokenizer::lexer::Lexed<'a>,
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    config: EvalSettings<'_>,
    #[cfg(feature = "date")] lazy_now: &std::cell::OnceCell<crate::Date>,
    mut lookups: Vec<(&'a str, bool)>,
) -> Result<Compiled, Located> {
    let mut parser = Parser::new(
        &mut lexed.tokens,
        &lexed.spans,
        token_registry,
        unit_registry,
        config.max_recursion_depth,
        buffers,
    );
    let root = parser.parse();
    let explicit_conversion = parser.has_explicit_conversion;
    let ast = parser.into_ast(buffers);
    buffers.keep_lexed(lexed);
    let root = match root {
        Ok(root) => root,
        Err(err) => {
            buffers.ast = ast;
            return Err(err);
        }
    };
    let variable_lookups = if lookups.is_empty() {
        Box::default()
    } else {
        lookups.sort_unstable();
        lookups.dedup();
        lookups
            .into_iter()
            .map(|(name, found)| (name.into(), found))
            .collect()
    };
    #[cfg(feature = "date")]
    let depends_on_clock = lazy_now.get().is_some();
    #[cfg(not(feature = "date"))]
    let depends_on_clock = false;
    Ok(Compiled {
        ast,
        root,
        #[cfg(feature = "compiled-vm")]
        vm: None,
        explicit_conversion,
        depends_on_clock,
        variable_lookups,
    })
}

/// [`compile`] using (and returning scratch space to) `buffers`.
#[allow(clippy::too_many_arguments)]
fn compile_with(
    buffers: &mut Buffers,
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    input: &str,
    config: EvalSettings<'_>,
    #[cfg(feature = "date")] lazy_now: &std::cell::OnceCell<crate::Date>,
    record_lookups: bool,
) -> Result<Compiled, Located> {
    let mut lookups = Vec::new();
    let lexed = lex_with(
        buffers,
        token_registry,
        unit_registry,
        variables,
        input,
        config,
        #[cfg(feature = "date")]
        lazy_now,
        record_lookups.then_some(&mut lookups),
    )?;
    parse_lexed(
        buffers,
        lexed,
        token_registry,
        unit_registry,
        config,
        #[cfg(feature = "date")]
        lazy_now,
        lookups,
    )
}

/// Evaluates a compiled expression and tidies the result's unit.
pub(crate) fn run(
    compiled: &Compiled,
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    config: EvalSettings<'_>,
    #[cfg(feature = "date")] lexed_now: Option<crate::Date>,
) -> Result<EvalResult, Located> {
    #[cfg(feature = "compiled-vm")]
    if let Some(ref bytecode) = compiled.vm
        && let Some(output) = bytecode.execute(variables, config)
    {
        return match output {
            vm::VmOutput::Plain(v) => Ok(EvalResult::Scalar(crate::Value::dimensionless(v))),
            vm::VmOutput::Scalar(mut val) => {
                if compiled.explicit_conversion {
                    val.simplify_unit_display_with_options(unit_registry, false);
                } else if config.auto_derived {
                    val.to_derived_in_place(unit_registry);
                    val.simplify_unit_display(unit_registry);
                } else {
                    val.simplify_unit_display(unit_registry);
                }
                Ok(EvalResult::Scalar(val))
            }
        };
    }

    let mut result = Evaluator::new(
        &compiled.ast,
        unit_registry,
        variables,
        config,
        #[cfg(feature = "date")]
        lexed_now,
    )
    .eval(compiled.root)?;
    if compiled.explicit_conversion {
        // Keep the unit the user asked for instead of merging it into another.
        result.simplify_unit_display_with_options(unit_registry, false);
    } else if config.auto_derived {
        result.to_derived_in_place(unit_registry);
        result.simplify_unit_display(unit_registry);
    } else {
        result.simplify_unit_display(unit_registry);
    }
    Ok(result)
}

/// Lexes, parses and evaluates `input` in one go.
pub(crate) fn evaluate_located(
    token_registry: &TokenRegistry,
    unit_registry: &UnitRegistry,
    variables: Option<&HashMap<String, EvalResult>>,
    input: &str,
    config: EvalSettings<'_>,
) -> Result<EvalResult, Located> {
    #[cfg(feature = "date")]
    let lazy_now = std::cell::OnceCell::new();
    let mut buffers = Buffers::take();
    let lexed = match lex_with(
        &mut buffers,
        token_registry,
        unit_registry,
        variables,
        input,
        config,
        #[cfg(feature = "date")]
        &lazy_now,
        None,
    ) {
        Ok(lexed) => lexed,
        Err(located) => {
            buffers.recycle();
            return Err(located);
        }
    };
    if let Some((mut result, explicit_conversion)) = fast_eval::try_fast_eval(
        &lexed.tokens,
        token_registry,
        unit_registry,
        variables,
        config,
    ) {
        buffers.keep_lexed(lexed);
        buffers.recycle();
        if explicit_conversion {
            result.simplify_unit_display_with_options(unit_registry, false);
        } else if config.auto_derived {
            result.to_derived_in_place(unit_registry);
            result.simplify_unit_display(unit_registry);
        } else {
            result.simplify_unit_display(unit_registry);
        }
        return Ok(result);
    }
    let compiled = match parse_lexed(
        &mut buffers,
        lexed,
        token_registry,
        unit_registry,
        config,
        #[cfg(feature = "date")]
        &lazy_now,
        Vec::new(),
    ) {
        Ok(compiled) => compiled,
        Err(located) => {
            buffers.recycle();
            return Err(located);
        }
    };
    // Share a "now" resolved while lexing with the evaluator, so both see the same instant.
    #[cfg(feature = "date")]
    let lexed_now = lazy_now.into_inner();
    let result = run(
        &compiled,
        unit_registry,
        variables,
        config,
        #[cfg(feature = "date")]
        lexed_now,
    );
    buffers.ast = compiled.ast;
    buffers.recycle();
    result
}
