//! Syntax tree produced by [`super::Parser`] and walked by [`super::eval::Evaluator`].
//!
//! Nodes live in a Structure-of-Arrays arena ([`Ast`]) and refer to each other by index, so
//! building a tree costs a handful of amortised vector pushes rather than an allocation per node.
//! Spans live in parallel `u32` arrays (`CompactSpan`, 8 B) so the hot `Kind` and `LedKind`
//! arrays stay compact (24 B each) and cache-dense.

use std::sync::Arc;

use crate::{
    AbacusError, BinaryOp, FunctionOp, UnaryOp, Unit, Value,
    evaluation::tokenizer::{
        lexer::Lexed,
        registry::binary::arithmetic::OpKind,
        tokens::{Span, Token},
    },
};
#[cfg(feature = "date")]
use crate::{Date, TimeZone};

/// Index of a node in [`Ast::nodes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NodeId(u32);

/// Compact 8-byte byte-range span stored in parallel SoA arrays (expressions exceeding 4 GiB
/// saturate safely at `u32::MAX`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct CompactSpan {
    start: u32,
    end: u32,
}

impl CompactSpan {
    #[inline]
    pub(crate) fn from_span(span: Span) -> Self {
        Self {
            start: u32::try_from(span.start).unwrap_or(u32::MAX),
            end: u32::try_from(span.end).unwrap_or(u32::MAX),
        }
    }

    #[inline]
    pub(crate) fn to_span(self) -> Span {
        Span::new(self.start as usize, self.end as usize)
    }
}

/// A contiguous range of [`Ast::leds`] or [`Ast::args`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slice {
    start: u32,
    len: u32,
}

impl Slice {
    #[inline]
    pub(crate) fn range(self) -> std::ops::Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }
}

/// A parsed expression stored in SoA layout: hot `nodes`/`leds` arrays are separated from
/// error-only `node_spans`/`led_spans`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ast {
    nodes: Vec<Kind>,
    node_spans: Vec<CompactSpan>,
    leds: Vec<LedKind>,
    led_spans: Vec<CompactSpan>,
    args: Vec<Arg>,
    converts: Vec<Convert>,
    afters: Vec<After>,
}

/// Buffers kept between evaluations on one thread, so that evaluating an expression doesn't
/// allocate for its tokens and tree once a few expressions have been seen. Taken whole at the
/// start of an evaluation and put back at the end (one thread-local access each).
#[derive(Default)]
pub(crate) struct Buffers {
    pub ast: Ast,
    pub leds: Vec<LedKind>,
    pub led_spans: Vec<CompactSpan>,
    pub args: Vec<Arg>,
    /// Always empty; `'static` only so it can be stored (see [`Buffers::lexed`]).
    tokens: Vec<Token<'static>>,
    spans: Vec<Span>,
}

/// Total heap bytes across all pooled vectors above which buffers are freed instead of kept.
const MAX_SPARE_BYTES: usize = 128 * 1024;

thread_local! {
    static SPARE: std::cell::Cell<Buffers> = std::cell::Cell::new(Buffers::default());
}

impl Buffers {
    /// This thread's spare buffers (empty ones if none are available).
    pub(crate) fn take() -> Self {
        SPARE.try_with(std::cell::Cell::take).unwrap_or_default()
    }

    fn total_bytes(&self) -> usize {
        self.ast.nodes.capacity() * std::mem::size_of::<Kind>()
            + self.ast.node_spans.capacity() * std::mem::size_of::<CompactSpan>()
            + self.ast.leds.capacity() * std::mem::size_of::<LedKind>()
            + self.ast.led_spans.capacity() * std::mem::size_of::<CompactSpan>()
            + self.ast.args.capacity() * std::mem::size_of::<Arg>()
            + self.ast.converts.capacity() * std::mem::size_of::<Convert>()
            + self.ast.afters.capacity() * std::mem::size_of::<After>()
            + self.leds.capacity() * std::mem::size_of::<LedKind>()
            + self.led_spans.capacity() * std::mem::size_of::<CompactSpan>()
            + self.args.capacity() * std::mem::size_of::<Arg>()
            + self.tokens.capacity() * std::mem::size_of::<Token<'static>>()
            + self.spans.capacity() * std::mem::size_of::<Span>()
    }

    /// Empties the buffers and keeps them for the next [`Buffers::take`] on this thread.
    pub(crate) fn recycle(mut self) {
        if self.total_bytes() > MAX_SPARE_BYTES {
            return;
        }
        self.ast.clear();
        self.leds.clear();
        self.led_spans.clear();
        self.args.clear();
        self.spans.clear();
        let _ = SPARE.try_with(|spare| spare.set(self));
    }

    /// Empty token and span buffers for the lexer.
    pub(crate) fn lexed<'a>(&mut self) -> Lexed<'a> {
        Lexed {
            tokens: std::mem::take(&mut self.tokens),
            spans: std::mem::take(&mut self.spans),
        }
    }

    /// Keeps the lexer's buffers once their tokens are no longer needed.
    pub(crate) fn keep_lexed(&mut self, lexed: Lexed<'_>) {
        let Lexed { mut tokens, spans } = lexed;
        tokens.clear();
        // Re-typing an empty vector to `'static` reuses its allocation (same layout).
        self.tokens = tokens.into_iter().map(|_| unreachable!()).collect();
        self.spans = spans;
    }
}

impl Ast {
    fn clear(&mut self) {
        self.nodes.clear();
        self.node_spans.clear();
        self.leds.clear();
        self.led_spans.clear();
        self.args.clear();
        self.converts.clear();
        self.afters.clear();
    }

    /// Makes room for an expression of `tokens` tokens (every node and operation consumes at
    /// least one token, so this avoids regrowing).
    pub(crate) fn reserve_for(&mut self, tokens: usize) {
        self.nodes.reserve(tokens);
        self.node_spans.reserve(tokens);
        let led_cap = tokens / 2 + 1;
        self.leds.reserve(led_cap);
        self.led_spans.reserve(led_cap);
    }

    pub(crate) fn shrink_to_fit(&mut self) {
        self.nodes.shrink_to_fit();
        self.node_spans.shrink_to_fit();
        self.leds.shrink_to_fit();
        self.led_spans.shrink_to_fit();
        self.args.shrink_to_fit();
        self.converts.shrink_to_fit();
        self.afters.shrink_to_fit();
    }

    #[inline]
    pub(crate) fn kind(&self, id: NodeId) -> &Kind {
        &self.nodes[id.0 as usize]
    }

    #[inline]
    pub(crate) fn span(&self, id: NodeId) -> Span {
        self.node_spans[id.0 as usize].to_span()
    }

    #[inline]
    pub(crate) fn leds(&self, slice: Slice) -> &[LedKind] {
        &self.leds[slice.range()]
    }

    #[inline]
    pub(crate) fn led_span(&self, slice: Slice, offset: usize) -> Span {
        self.led_spans[slice.start as usize + offset].to_span()
    }

    #[inline]
    pub(crate) fn args(&self, slice: Slice) -> &[Arg] {
        &self.args[slice.range()]
    }

    #[inline]
    pub(crate) fn convert(&self, idx: u32) -> &Convert {
        &self.converts[idx as usize]
    }

    #[inline]
    pub(crate) fn after(&self, idx: u32) -> &After {
        &self.afters[idx as usize]
    }

    pub(crate) fn push_convert(&mut self, convert: Convert) -> u32 {
        let id = u32::try_from(self.converts.len()).expect("expression too large");
        self.converts.push(convert);
        id
    }

    pub(crate) fn push_after(&mut self, after: After) -> u32 {
        let id = u32::try_from(self.afters.len()).expect("expression too large");
        self.afters.push(after);
        id
    }

    pub(crate) fn push(&mut self, kind: Kind, span: Span) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("expression too large"));
        self.nodes.push(kind);
        self.node_spans.push(CompactSpan::from_span(span));
        id
    }

    /// Moves `scratch[mark..]` and `span_scratch[mark..]` into the arena.
    pub(crate) fn push_leds(
        &mut self,
        scratch: &mut Vec<LedKind>,
        span_scratch: &mut Vec<CompactSpan>,
        mark: usize,
    ) -> Slice {
        debug_assert_eq!(scratch.len(), span_scratch.len());
        let slice = Self::move_into(&mut self.leds, scratch, mark);
        let span_slice = Self::move_into(&mut self.led_spans, span_scratch, mark);
        debug_assert_eq!(slice, span_slice);
        slice
    }

    /// Moves `scratch[mark..]` into the arena, returning where it now lives.
    pub(crate) fn push_args(&mut self, scratch: &mut Vec<Arg>, mark: usize) -> Slice {
        Self::move_into(&mut self.args, scratch, mark)
    }

    fn move_into<T>(dst: &mut Vec<T>, scratch: &mut Vec<T>, mark: usize) -> Slice {
        let start = u32::try_from(dst.len()).expect("expression too large");
        let len = u32::try_from(scratch.len() - mark).expect("expression too large");
        if mark == 0 && dst.is_empty() {
            // Typically the only (or outermost) chain: hand over the whole buffer.
            std::mem::swap(dst, scratch);
        } else {
            dst.extend(scratch.drain(mark..));
        }
        Slice { start, len }
    }

    /// Whether `id` could evaluate to a date. Conservative: `false` only when it certainly
    /// doesn't (numbers, units, intervals, arithmetic on those).
    #[cfg(feature = "date")]
    pub(crate) fn may_be_date(&self, id: NodeId) -> bool {
        match self.kind(id) {
            Kind::Value(_) | Kind::Number(_) | Kind::Unit(_) | Kind::PercentChange { .. } => false,
            #[cfg(feature = "intervals")]
            Kind::Interval { .. } => false,
            Kind::Prefix { operand, .. } => self.may_be_date(*operand),
            Kind::Ident(_) | Kind::Date(_) | Kind::Call { .. } | Kind::RelPrefix { .. } => true,
            Kind::Chain { head, ops } => self
                .leds(*ops)
                .iter()
                .fold(self.may_be_date(*head), |d, l| self.may_yield_date(l, d)),
        }
    }

    #[cfg(not(feature = "date"))]
    #[inline(always)]
    pub(crate) fn may_be_date(&self, _id: NodeId) -> bool {
        false
    }

    /// Whether applying `led` to a value that may be a date (`lhs`) may give a date.
    #[cfg(feature = "date")]
    pub(crate) fn may_yield_date(&self, led: &LedKind, lhs: bool) -> bool {
        match led {
            LedKind::BuiltinBinary { rhs, .. } | LedKind::Binary { rhs, .. } => {
                lhs || self.may_be_date(*rhs)
            }
            LedKind::Postfix(_) => lhs,
            LedKind::Convert(idx) => match &self.convert(*idx).target {
                Target::Zone { .. } | Target::Expr { .. } => lhs,
                Target::PercentOf(_) | Target::Radix(_) | Target::BareHour(_) | Target::Date(_) => {
                    false
                }
            },
            LedKind::Ago | LedKind::FromNow | LedKind::Before { .. } | LedKind::After(_) => true,
            LedKind::PercentTag(_) | LedKind::Until { .. } | LedKind::Property(_) => false,
            #[cfg(feature = "intervals")]
            LedKind::Range { .. } => false,
        }
    }

    #[cfg(not(feature = "date"))]
    #[inline(always)]
    pub(crate) fn may_yield_date(&self, _led: &LedKind, _lhs: bool) -> bool {
        false
    }

    /// The last percentage tag written in `id` (`15% tax` -> `tax`), in source order.
    pub(crate) fn last_percent_tag(&self, id: NodeId) -> Option<&'static str> {
        match self.kind(id) {
            Kind::Chain { head, ops } => {
                let mut tag = self.last_percent_tag(*head);
                for led in self.leds(*ops) {
                    match led {
                        LedKind::PercentTag(t) => tag = Some(t),
                        LedKind::BuiltinBinary { rhs, .. } | LedKind::Binary { rhs, .. } => {
                            tag = self.last_percent_tag(*rhs).or(tag);
                        }
                        LedKind::After(idx) => {
                            let after = *self.after(*idx);
                            let inner = after.rhs.and_then(|rhs| self.last_percent_tag(rhs));
                            tag = after.tag.map(|(t, _)| t).or(inner).or(tag);
                        }
                        _ => {}
                    }
                }
                tag
            }
            Kind::Prefix { operand, .. } => self.last_percent_tag(*operand),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Kind {
    /// A number with a unit folded in by the lexer (`5 m`, `$3`).
    Value(Value),
    /// A bare number.
    Number(f64),
    /// A unit on its own (`m`, `km/h`): one of that unit.
    Unit(Arc<Unit>),
    /// A variable or constant, looked up when evaluated.
    Ident(Box<str>),
    /// A date or time literal (boxed: dates are large and rare).
    #[cfg(feature = "date")]
    Date(Box<Date>),
    /// `[lo, hi]`.
    #[cfg(feature = "intervals")]
    Interval { lo: NodeId, hi: NodeId },
    /// A prefix operator (`-x`, `sqrt x`).
    Prefix { op: Arc<UnaryOp>, operand: NodeId },
    /// A function call.
    Call { func: Arc<FunctionOp>, args: Slice },
    /// `% change from a to b`.
    PercentChange { from: NodeId, to: NodeId },
    /// A leading `in`/`after`/`ago`/… applied to a duration (`in 3 hours`, `before 07-08-2026`).
    #[cfg(feature = "date")]
    RelPrefix { op: RelPrefix, operand: NodeId },
    /// An operand followed by infix and postfix operations, applied left to right.
    Chain { head: NodeId, ops: Slice },
}

#[cfg(feature = "date")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RelPrefix {
    /// `in 3 hours`, `after 2 days`: now + duration.
    Forward,
    /// `before 2 days`, `ago 2 days`: now - duration.
    Backward,
    /// `until <date>`: whole days from now.
    Until,
}

/// A function argument.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Arg {
    Expr(NodeId),
    /// `start..end` or `start..end..step`, expanded to its values.
    Range {
        start: NodeId,
        end: NodeId,
        step: Option<NodeId>,
    },
}

/// An infix or postfix operation applied to the value accumulated so far in a [`Kind::Chain`].
#[derive(Debug, Clone)]
pub(crate) enum LedKind {
    /// `20% tip`: requires a percentage.
    PercentTag(&'static str),
    /// `5!`
    Postfix(Arc<UnaryOp>),
    /// Built-in arithmetic operator (`+`, `-`, `*`, `/`, `per`, `%`, `^`), resolved once at parse
    /// time so evaluation skips `op_kind` and avoids `Arc<BinaryOp>` refcount traffic.
    BuiltinBinary {
        op: &'static BinaryOp,
        kind: OpKind,
        rhs: NodeId,
    },
    /// Any other binary operator (`of`, `off`, `more than`, `less than`, custom ops).
    Binary { op: Arc<BinaryOp>, rhs: NodeId },
    /// `a..b` outside a function call: an interval.
    #[cfg(feature = "intervals")]
    Range { hi: NodeId },
    /// `a in b` (stored in [`Ast::converts`] arena — zero per-eval `Box` allocation).
    Convert(u32),
    /// `3 days ago`
    #[cfg(feature = "date")]
    Ago,
    /// `3 days from now`
    #[cfg(feature = "date")]
    FromNow,
    /// `3 days before [date]`
    #[cfg(feature = "date")]
    Before { date: Option<NodeId> },
    /// `3 days after [date]` or `$50 after 15% tax` (stored in [`Ast::afters`] arena).
    After(u32),
    /// `x until <date>`
    #[cfg(feature = "date")]
    Until { target: NodeId },
    /// `.slope`
    Property(Box<str>),
}

const _: () = assert!(std::mem::size_of::<Kind>() <= 24);
const _: () = assert!(std::mem::size_of::<LedKind>() <= 24);

/// Operands of `after`, which is either date arithmetic or a percentage increase depending on
/// the left-hand side (decided when evaluated).
#[derive(Debug, Clone, Copy)]
pub(crate) struct After {
    pub rhs: Option<NodeId>,
    /// Whether `rhs` began like a date expression (only then does date arithmetic use it).
    pub rhs_is_date: bool,
    /// A percentage tag right after `rhs` (`$50 after 20% off`).
    pub tag: Option<(&'static str, Span)>,
}

#[derive(Debug, Clone)]
pub(crate) struct Convert {
    /// Whether the converted expression contains a written unit (see `Value::convert_to`).
    pub lhs_has_unit: bool,
    pub target: Target,
}

#[derive(Debug, Clone)]
pub(crate) enum Target {
    /// `x as % of base`
    PercentOf(NodeId),
    /// `255 in hex`, `255 in bin`, `255 in oct`, `0xff in dec`
    Radix(u32),
    /// A bare hour after a date-time (`today at 12 to 1`), else a plain number.
    #[cfg(feature = "date")]
    BareHour(f64),
    /// A date literal: the span between two dates.
    #[cfg(feature = "date")]
    Date(Box<Date>),
    /// A timezone; for non-dates, the unit of the same name (if any).
    #[cfg(feature = "date")]
    Zone {
        tz: TimeZone,
        unit: Result<Arc<Unit>, AbacusError>,
    },
    /// Any other expression.
    Expr {
        node: NodeId,
        /// Whether the target has a magnitude (`in 20 days`) rather than being a pure unit.
        has_magnitude: bool,
    },
}

/// An error with the source location it applies to (the innermost one wins).
///
/// Boxed so that the `Result`s passed around while parsing and evaluating stay small: errors
/// are rare, successes are not.
#[derive(Debug, Clone)]
pub(crate) struct Located(Box<LocatedError>);

#[derive(Debug, Clone)]
pub(crate) struct LocatedError {
    pub error: AbacusError,
    pub span: Option<Span>,
    pub note: Option<UnitsNote>,
}

/// The units on either side of an operator that rejected them, rendered as a note (`m + s`)
/// only when a diagnostic is actually shown.
#[derive(Debug, Clone)]
pub(crate) struct UnitsNote {
    pub lhs: Arc<crate::Unit>,
    pub op: &'static str,
    pub rhs: Arc<crate::Unit>,
}

impl UnitsNote {
    pub(crate) fn render(&self) -> String {
        let name = |u: &crate::Unit| {
            let s = u.display.render();
            if s.is_empty() {
                "a number".to_string()
            } else {
                s
            }
        };
        format!("{} {} {}", name(&self.lhs), self.op, name(&self.rhs))
    }
}

impl Located {
    #[cold]
    #[inline(never)]
    pub(crate) fn new(error: AbacusError, span: Option<Span>, note: Option<UnitsNote>) -> Self {
        Self(Box::new(LocatedError { error, span, note }))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn from_error_at(error: AbacusError, span: Span) -> Self {
        Self(Box::new(LocatedError {
            error,
            span: Some(span),
            note: None,
        }))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn attach_span(mut self, span: Span) -> Self {
        self.0.span.get_or_insert(span);
        self
    }

    pub(crate) fn into_inner(self) -> LocatedError {
        *self.0
    }
}

impl std::ops::Deref for Located {
    type Target = LocatedError;
    fn deref(&self) -> &LocatedError {
        &self.0
    }
}

impl From<AbacusError> for Located {
    #[cold]
    #[inline(never)]
    fn from(error: AbacusError) -> Self {
        Self::new(error, None, None)
    }
}

/// Attaches a span to an error that doesn't have one yet.
pub(crate) trait At<T> {
    fn at(self, span: Span) -> Result<T, Located>;
}

impl<T> At<T> for Result<T, AbacusError> {
    #[inline(always)]
    fn at(self, span: Span) -> Result<T, Located> {
        match self {
            Ok(v) => Ok(v),
            Err(error) => Err(Located::from_error_at(error, span)),
        }
    }
}

impl<T> At<T> for Result<T, Located> {
    #[inline(always)]
    fn at(self, span: Span) -> Result<T, Located> {
        match self {
            Ok(v) => Ok(v),
            Err(located) => Err(located.attach_span(span)),
        }
    }
}
