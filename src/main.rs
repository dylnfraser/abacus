//! `abacus` command-line calculator.
//!
//! ```text
//! abacus "10 N * 5 m" "100 km/h in m/s"   # evaluate each argument
//! echo "x = 5 m" | abacus                 # evaluate stdin line by line
//! abacus --degrees --decimals 3 "sin 30"  # with options
//! abacus --demo                           # feature tour
//! ```

use std::io::{BufRead, IsTerminal};
use std::process::ExitCode;

use abacus::Abacus;

/// Like `println!`, but exits quietly on a broken pipe (`abacus --demo | head`)
/// while surfacing real I/O write errors.
macro_rules! out {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(err) = writeln!(std::io::stdout(), $($arg)*) {
            if err.kind() == std::io::ErrorKind::BrokenPipe {
                std::process::exit(0);
            }
            let _ = writeln!(std::io::stderr(), "error: failed to write stdout: {err}");
            std::process::exit(1);
        }
    }};
}

#[path = "cli_options.rs"]
mod cli_options;

const USAGE_HEAD: &str = "\
Usage: abacus [OPTIONS] [EXPRESSION]...

Evaluates each EXPRESSION. Unquoted words that are not expressions on their
own are joined into one (abacus 5 m + 3 m); otherwise, and whenever a word
starts with '-', each argument is a separate expression. Quote expressions that
contain shell metacharacters (*, (, ), <, >). With no expressions, reads one
expression per line from stdin; blank lines and lines starting with '#' are
skipped. Variables assigned with `name = expr` persist across expressions.

Options:";

const USAGE_TAIL: &str = "  --demo                 Print a tour of supported features
  -h, --help             Print this help
  -V, --version          Print version
  --                     Treat all following arguments as expressions";

fn usage() -> String {
    format!(
        "{USAGE_HEAD}\n{}\n{USAGE_TAIL}",
        cli_options::options_help()
    )
}

const DEMO: &[(&str, &[&str])] = &[
    #[cfg(not(feature = "units"))]
    (
        "Arithmetic & Math",
        &["2 + 3 * 4", "sqrt(144)", "sin(pi / 6)"],
    ),
    #[cfg(feature = "units")]
    (
        "Physical Unit Arithmetic",
        &["10 N * 5 m", "100 km / 2 h to m/s", "500 J / 10 s"],
    ),
    #[cfg(all(feature = "units", feature = "intervals"))]
    (
        "Interval Arithmetic",
        &[
            "[9.8 m, 10.2 m] / [1.9 s, 2.1 s]",
            "5 m + [1 m, 3 m]",
            "[1 km, 2 km] to m",
            "[10 N, 20 N] * [2 m, 5 m]",
        ],
    ),
    #[cfg(all(feature = "units", feature = "hypothesis-tests"))]
    (
        "Inferential Statistics & Confidence Intervals",
        &[
            "TInterval(10 m, 12 m, 11 m, 14 m)",
            "ZInterval(100 m, 15 m, 100)",
            "1-PropZInt(45, 100)",
            "2-SampTInt(100 m, 15 m, 25, 90 m, 10 m, 30)",
        ],
    ),
    #[cfg(all(feature = "units", feature = "hypothesis-tests"))]
    (
        "Hypothesis Testing",
        &[
            "ZTest(100 m, 105 m, 15 m, 50)",
            "ZTest(100 m, 105 m, 15 m, 50).p_value",
            "TTest(100 m, 105 m, 15 m, 25)",
            "2-SampTTest(100 m, 15 m, 25, 90 m, 10 m, 30)",
            "Chi2Test(15, 25, 10, 30).p_value",
        ],
    ),
    #[cfg(all(feature = "units", feature = "regression"))]
    (
        "Dimension-Aware Linear Regression & Dot Property Access",
        &[
            "linreg(1 s, 2 s, 3 s, 4 s, 10 m, 20 m, 30 m, 40 m)",
            "linreg(1 s, 2 s, 3 s, 4 s, 15 m, 25 m, 35 m, 45 m).intercept",
            "linreg(1 s, 2 s, 3 s, 4 s, 10 m, 20 m, 30 m, 40 m).slope * 5 s",
        ],
    ),
    #[cfg(all(feature = "units", feature = "date"))]
    (
        "Dates, Times & Time Zones",
        &[
            "07-08-2026 + 5 days",
            "2026/08/07 - 2 weeks",
            "2026-08-07 10:30:00 + 3 hours",
            "07-08-2026 10:00 AM EST to PST",
            "2026-08-07 10:00:00 -04:00 to +02:00",
            "07-08-2026 to 17-08-2026 in days",
            "year(17-08-2026)",
            "07-08-2026.day_of_week",
            "last thursday at 3pm",
            "in 3 hours",
            "date(2026, 8, 7, 10, 54, 49)",
        ],
    ),
    #[cfg(all(feature = "units", feature = "date"))]
    (
        "Business Days",
        &[
            "07-08-2026 + 5 business days",
            "workdays(07-08-2026, 14-08-2026)",
            "is_weekend(07-08-2026)",
        ],
    ),
    #[cfg(all(feature = "units", feature = "currencies"))]
    (
        "Customary Units & Currencies",
        &[
            "5 pounds to kg",
            "1 gal in L",
            "1 imp_gal in L",
            "2 tonnes in ton",
            #[cfg(feature = "scientific-units")]
            "1 kWh in BTU",
            "$50 + €20 in USD",
        ],
    ),
];

fn run_demo(calc: &Abacus) -> bool {
    let mut ok = true;
    for (i, (title, exprs)) in DEMO.iter().enumerate() {
        out!("{}. {title}", i + 1);
        for expr in *exprs {
            match calc.eval(expr) {
                Ok(res) => out!("  {expr} = {}", calc.format_result(&res)),
                Err(err) => {
                    ok = false;
                    out!("  {expr} => error: {err}");
                }
            }
        }
        out!();
    }
    ok
}

/// The arguments joined into one expression, when there are several, none starts with `-` (as
/// in `abacus 5 -3`), and some are not expressions on their own (`+`, `km`, `in`: no number,
/// or an error): the shell split one unquoted expression into words. Separately quoted complete expressions
/// (`abacus "5 km" "3 m"`) are left alone.
fn joined_expression(calc: &Abacus, exprs: &[String]) -> Option<String> {
    (exprs.len() > 1
        && !exprs.iter().any(|e| e.starts_with('-'))
        && exprs
            .iter()
            .any(|e| !e.contains(|c: char| c.is_ascii_digit()) || calc.eval(e).is_err()))
    .then(|| exprs.join(" "))
}

/// Evaluates one expression, printing the result to stdout or the error to stderr.
fn eval_one(calc: &mut Abacus, expr: &str) -> bool {
    match calc.eval_mut_detailed(expr) {
        Ok(res) => {
            out!("{}", calc.format_result(&res));
            true
        }
        Err(diagnostic) => {
            // The diagnostic shows the expression with a caret under the problem.
            eprintln!("error: {diagnostic}");
            false
        }
    }
}

fn main() -> ExitCode {
    let args = match cli_options::parse_cli(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("error: {message}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };
    if args.help {
        out!("{}", usage());
        return ExitCode::SUCCESS;
    }
    if args.version {
        out!("abacus {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if !args.demo && args.exprs.is_empty() && std::io::stdin().is_terminal() {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    }

    let mut calc = Abacus::standard();
    args.options.apply(&mut calc);

    if args.demo {
        return if run_demo(&calc) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let mut ok = true;
    if args.exprs.is_empty() {
        let stdin = std::io::stdin();
        let mut reader = stdin.lock();
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let expr = line.trim();
                    if expr.is_empty() || expr.starts_with('#') {
                        continue;
                    }
                    ok &= eval_one(&mut calc, expr);
                }
                Err(_) => {
                    eprintln!("error: failed to read stdin");
                    return ExitCode::FAILURE;
                }
            }
        }
    } else if let Some(joined) = joined_expression(&calc, &args.exprs)
        && let Ok(res) = calc.eval_mut(&joined)
    {
        // `abacus 5 m + 3 m` without quotes: the shell splits one expression into words.
        out!("{}", calc.format_result(&res));
    } else {
        // Separately quoted expressions (`abacus "x = 5" "x * 2"`), or words that don't form
        // one expression together.
        for expr in &args.exprs {
            ok &= eval_one(&mut calc, expr);
        }
    }

    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
