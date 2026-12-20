//! Checks a script without running it: compilation, then a walk of its AST
//! (unknown functions, key combinations, arguments asked before running).
//!
//! Used by the editor, the rows and the runs. Problems hold pieces of the
//! script: they are shown, never logged (only their line may be).

use rhai::{AST, ASTNode, Engine, EvalAltResult, Expr, LexError, ParseError, ParseErrorType, Stmt};

use super::catalog::{self, Function, Type};
use super::closest;
use super::engine;
use super::keys::{KeyCombo, KeyError};
use crate::i18n::I18n;
use crate::snippets::placeholder;

/// The source of a snippet, by its name.
pub type SnippetSource<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// What a script refers to outside of itself. Without one of them, its
/// check is skipped.
#[derive(Default, Clone, Copy)]
pub struct Context<'a> {
    /// Flair's global shortcut.
    pub hotkey: Option<&'a KeyCombo>,
    /// Whether an application has this name (or id) on this computer.
    pub app: Option<&'a dyn Fn(&str) -> bool>,
    /// Source of the snippet with this name, its cited snippets inlined.
    pub snippet: Option<&'a SnippetSource<'a>>,
}

/// Where a problem is: 1-based line and column, in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub place: Place,
    pub kind: ProblemKind,
}

/// A value written as is in the script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Literal {
    Text,
    Integer,
    Decimal,
    Bool,
    Char,
    List,
    Map,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProblemKind {
    // Compilation.
    /// Nothing but comments.
    Empty,
    /// `)`, `}`, `;`…
    MissingToken(String),
    /// Rhai expects a comma where the parenthesis may as well be missing.
    MissingInCall,
    /// The same in a list.
    MissingInList,
    UnterminatedString,
    UnexpectedEnd,
    Unexpected(String),
    ExpressionExpected,
    UndefinedVariable(String),
    Reserved(String),
    Constant(String),
    DuplicateFunction(String),
    BreakOutsideLoop,
    TooDeep,
    /// Anything else, in Rhai's English words.
    Other(String),
    // Calls.
    WrongCount {
        function: &'static Function,
    },
    WrongType {
        function: &'static str,
        expected: Type,
        found: Literal,
    },
    Combo {
        text: String,
        error: KeyError,
    },
    KeyRepeat,
    WaitTime,
    ArgumentName,
    ArgumentValue,
    ArgumentConflict(String),
    TooManyArguments,
    // Warnings.
    UnknownFunction {
        name: String,
        suggestion: Option<String>,
    },
    UnknownApp(String),
    UnknownSnippet(String),
}

/// A value asked before running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub key: ArgumentKey,
    /// Optional when there is one.
    pub default: Option<String>,
    /// A closed list, empty for a free text.
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArgumentKey {
    Named(String),
    /// An unnamed `{argument}` of a pasted snippet.
    Unnamed {
        snippet: String,
        index: usize,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// In the order of the script. The macro cannot be saved nor run.
    pub errors: Vec<Problem>,
    pub warnings: Vec<Problem>,
    /// In the order of the script, each once.
    pub arguments: Vec<Argument>,
}

/// Checks scripts with one engine; dropped as soon as they are checked.
pub struct Checker {
    engine: Engine,
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

impl Checker {
    pub fn new() -> Self {
        Self {
            engine: engine::base(),
        }
    }

    pub fn check(&self, script: &str, cx: &Context<'_>) -> Report {
        let ast = match self.engine.compile(script) {
            Ok(ast) => ast,
            Err(error) => {
                return Report {
                    errors: vec![syntax(&error, script)],
                    ..Report::default()
                };
            }
        };
        if ast.statements().is_empty() && ast.iter_functions().next().is_none() {
            return Report {
                errors: vec![Problem {
                    place: Place { line: 1, column: 1 },
                    kind: ProblemKind::Empty,
                }],
                ..Report::default()
            };
        }
        self.walk(&ast, cx)
    }

    fn walk(&self, ast: &AST, cx: &Context<'_>) -> Report {
        let own: Vec<String> = ast.iter_functions().map(|f| f.name.to_owned()).collect();
        let mut calls = Calls {
            own: &own,
            cx,
            errors: Vec::new(),
            warnings: Vec::new(),
            unknown: Vec::new(),
            arguments: Vec::new(),
        };
        ast.walk(&mut |path: &[ASTNode<'_>]| {
            let call = match path.last() {
                Some(
                    ASTNode::Expr(Expr::FnCall(call, at)) | ASTNode::Stmt(Stmt::FnCall(call, at)),
                ) => Some((call, at, false)),
                Some(ASTNode::Expr(Expr::MethodCall(call, at))) => Some((call, at, true)),
                _ => None,
            };
            if let Some((call, at, method)) = call
                && call.op_token.is_none()
            {
                calls.call(&call.name, &call.args, place(*at), method);
            }
            true
        });
        let Calls {
            mut errors,
            mut warnings,
            unknown,
            mut arguments,
            ..
        } = calls;
        if !unknown.is_empty() {
            // Only listed when needed: there are hundreds of them.
            let known = engine::function_names(&self.engine);
            for Unknown {
                name,
                place,
                values,
            } in unknown
            {
                let exists = known.binary_search(&name).is_ok();
                // `keys("tab")`: Rhai has a `keys`, but for a map only.
                let misused =
                    exists && values.is_some_and(|v| !engine::accepts(&self.engine, &name, &v));
                if exists && !misused {
                    continue;
                }
                let ours = catalog::FUNCTIONS
                    .iter()
                    .map(|f| f.name)
                    .chain(own.iter().map(String::as_str));
                let suggestion = if misused {
                    closest(&name, ours)
                } else {
                    closest(&name, ours.chain(known.iter().map(String::as_str)))
                };
                if misused && suggestion.is_none() {
                    continue;
                }
                let suggestion = suggestion.map(str::to_owned);
                warnings.push(Problem {
                    place,
                    kind: ProblemKind::UnknownFunction { name, suggestion },
                });
            }
        }
        // The walk visits the functions after the rest.
        arguments.sort_by_key(|(at, _)| *at);
        let arguments = distinct(arguments, &mut errors);
        errors.sort_by_key(|p| p.place);
        warnings.sort_by_key(|p| p.place);
        Report {
            errors,
            warnings,
            arguments,
        }
    }
}

/// Each argument once. `arg("ton")` alone refers to the one described
/// elsewhere; two different descriptions are an error.
fn distinct(found: Vec<(Place, Argument)>, errors: &mut Vec<Problem>) -> Vec<Argument> {
    let mut out: Vec<Argument> = Vec::new();
    for (place, argument) in found {
        let bare = argument.default.is_none() && argument.choices.is_empty();
        let Some(known) = out.iter_mut().find(|a| a.key == argument.key) else {
            out.push(argument);
            if out.len() == catalog::MAX_ARGUMENTS + 1 {
                errors.push(Problem {
                    place,
                    kind: ProblemKind::TooManyArguments,
                });
            }
            continue;
        };
        if known.default.is_none() && known.choices.is_empty() {
            *known = argument;
        } else if !bare
            && *known != argument
            && let ArgumentKey::Named(name) = &argument.key
        {
            errors.push(Problem {
                place,
                kind: ProblemKind::ArgumentConflict(name.clone()),
            });
        }
    }
    out
}

/// The questions of a snippet (its source, cited snippets inlined).
pub fn snippet_arguments(name: &str, source: &str) -> Vec<Argument> {
    placeholder::analyze(source)
        .into_iter()
        .filter_map(|found| {
            let key = match found.argument? {
                placeholder::ArgumentKey::Named(name) => ArgumentKey::Named(name),
                placeholder::ArgumentKey::Unnamed(index) => ArgumentKey::Unnamed {
                    snippet: name.to_owned(),
                    index,
                },
            };
            let placeholder = found.placeholder?;
            Some(Argument {
                key,
                default: placeholder.option("default").map(str::to_owned),
                choices: placeholder
                    .option("options")
                    .map(placeholder::choices)
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// A function that is not Flair's nor the script's.
struct Unknown {
    name: String,
    place: Place,
    /// Types of the values given, `None` when computed; `None` for a
    /// method, whose first value is before the dot.
    values: Option<Vec<Option<Literal>>>,
}

/// The calls of a script, as they are visited.
struct Calls<'a> {
    /// Functions of the script.
    own: &'a [String],
    cx: &'a Context<'a>,
    errors: Vec<Problem>,
    warnings: Vec<Problem>,
    /// Neither Flair's nor the script's: Rhai's, or unknown.
    unknown: Vec<Unknown>,
    arguments: Vec<(Place, Argument)>,
}

impl Calls<'_> {
    fn error(&mut self, place: Place, kind: ProblemKind) {
        self.errors.push(Problem { place, kind });
    }

    fn call(&mut self, name: &str, args: &[Expr], at: Place, method: bool) {
        if self.own.iter().any(|f| f == name) {
            return;
        }
        let Some(function) = catalog::get(name) else {
            // Names the parser builds (`get$x`) are not typed by the user.
            if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                self.unknown.push(Unknown {
                    name: name.to_owned(),
                    place: at,
                    values: (!method).then(|| args.iter().map(literal).collect()),
                });
            }
            return;
        };
        if method {
            // `text.paste()`: its first parameter is before the dot.
            if function.name == "arg" {
                self.error(at, ProblemKind::ArgumentName);
            }
            return;
        }
        if !function.counts().contains(&args.len()) {
            self.error(at, ProblemKind::WrongCount { function });
            return;
        }
        for (i, arg) in args.iter().enumerate() {
            let Some(found) = literal(arg) else {
                continue;
            };
            let mut expected = function
                .forms
                .iter()
                .filter(|f| f.len() == args.len())
                .map(|f| f[i].kind);
            let first = expected.clone().next();
            if !expected.any(|kind| accepts(kind, found))
                && let Some(expected) = first
            {
                self.error(
                    place(arg.position()),
                    ProblemKind::WrongType {
                        function: function.name,
                        expected,
                        found,
                    },
                );
                return;
            }
        }
        let first_text = args.first().and_then(text);
        let first_place = args.first().map_or(at, |a| place(a.position()));
        match function.name {
            "key" => {
                if let Some(combo) = first_text
                    && let Err(error) =
                        KeyCombo::parse(combo).and_then(|c| c.allowed(self.cx.hotkey))
                {
                    let text = combo.to_owned();
                    self.error(first_place, ProblemKind::Combo { text, error });
                }
                if let Some(arg) = args.get(1)
                    && integer(arg).is_some_and(|n| !catalog::KEY_REPEAT.contains(&n))
                {
                    self.error(place(arg.position()), ProblemKind::KeyRepeat);
                }
            }
            "wait" => {
                if args
                    .first()
                    .and_then(integer)
                    .is_some_and(|n| !catalog::WAIT_MS.contains(&n))
                {
                    self.error(first_place, ProblemKind::WaitTime);
                }
            }
            "launch" | "focus" | "wait_window" => {
                if let (Some(name), Some(exists)) = (first_text, self.cx.app)
                    && !exists(name)
                {
                    self.warnings.push(Problem {
                        place: first_place,
                        kind: ProblemKind::UnknownApp(name.to_owned()),
                    });
                }
            }
            "snippet" | "paste_snippet" => {
                let (Some(name), Some(source)) = (first_text, self.cx.snippet) else {
                    return;
                };
                match source(name) {
                    None => self.warnings.push(Problem {
                        place: first_place,
                        kind: ProblemKind::UnknownSnippet(name.to_owned()),
                    }),
                    Some(source) if function.name == "paste_snippet" => {
                        let asked = snippet_arguments(name, &source);
                        self.arguments
                            .extend(asked.into_iter().map(|a| (first_place, a)));
                    }
                    Some(_) => {}
                }
            }
            "arg" => self.argument(args, first_place),
            _ => {}
        }
    }

    fn argument(&mut self, args: &[Expr], at: Place) {
        let Some(name) = args
            .first()
            .and_then(text)
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            self.error(at, ProblemKind::ArgumentName);
            return;
        };
        let mut argument = Argument {
            key: ArgumentKey::Named(name.to_owned()),
            default: None,
            choices: Vec::new(),
        };
        if let Some(second) = args.get(1) {
            // Asked before running: nothing can be computed here.
            if let Some(default) = text(second) {
                argument.default = Some(default.to_owned());
            } else if let Some(choices) = texts(second) {
                argument.choices = choices;
            } else {
                self.error(place(second.position()), ProblemKind::ArgumentValue);
                return;
            }
        }
        self.arguments.push((at, argument));
    }
}

fn accepts(kind: Type, found: Literal) -> bool {
    match kind {
        Type::Combo | Type::Text => found == Literal::Text,
        Type::Integer => found == Literal::Integer,
        Type::List => found == Literal::List,
    }
}

/// The type of a value written as is; `None` when it is computed.
fn literal(e: &Expr) -> Option<Literal> {
    Some(match e {
        Expr::StringConstant(..) | Expr::InterpolatedString(..) => Literal::Text,
        Expr::IntegerConstant(..) => Literal::Integer,
        Expr::FloatConstant(..) => Literal::Decimal,
        Expr::BoolConstant(..) => Literal::Bool,
        Expr::CharConstant(..) => Literal::Char,
        Expr::Array(..) => Literal::List,
        Expr::Map(..) => Literal::Map,
        Expr::Unit(..) => Literal::Nothing,
        Expr::DynamicConstant(value, _) if value.is_array() => Literal::List,
        Expr::DynamicConstant(value, _) if value.is_map() => Literal::Map,
        _ => return None,
    })
}

fn text(e: &Expr) -> Option<&str> {
    match e {
        Expr::StringConstant(text, _) => Some(text.as_str()),
        _ => None,
    }
}

fn integer(e: &Expr) -> Option<i64> {
    match e {
        Expr::IntegerConstant(n, _) => Some(*n),
        _ => None,
    }
}

/// A list of one or more texts.
fn texts(e: &Expr) -> Option<Vec<String>> {
    let list: Vec<String> = match e {
        Expr::Array(items, _) => items
            .iter()
            .map(|i| text(i).map(str::to_owned))
            .collect::<Option<_>>()?,
        Expr::DynamicConstant(value, _) => value
            .read_lock::<rhai::Array>()?
            .iter()
            .map(|i| i.clone().into_string().ok())
            .collect::<Option<_>>()?,
        _ => return None,
    };
    (!list.is_empty()).then_some(list)
}

fn place(at: rhai::Position) -> Place {
    Place {
        line: at.line().unwrap_or(1),
        column: at.position().unwrap_or(1),
    }
}

/// The end of the script (errors without a position).
fn end(script: &str) -> Place {
    Place {
        line: script.lines().count().max(1),
        column: script.lines().last().map_or(1, |l| l.chars().count() + 1),
    }
}

/// Rhai sees that something is missing at the next word: when that word
/// begins its line, the problem is at the end of the line before.
fn before(at: Place, script: &str) -> Place {
    let lines: Vec<&str> = script.lines().collect();
    let begins = lines
        .get(at.line - 1)
        .is_some_and(|l| l.chars().take(at.column - 1).all(char::is_whitespace));
    if !begins {
        return at;
    }
    // Comments are skipped; a line ending with one counts up to it.
    lines[..at.line - 1]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with("//"))
        .map_or(at, |(i, l)| Place {
            line: i + 1,
            column: l.trim_end().chars().count() + 1,
        })
}

fn syntax(error: &ParseError, script: &str) -> Problem {
    use ProblemKind as K;
    let mut at = if error.position().is_none() {
        end(script)
    } else {
        place(error.position())
    };
    let kind = match error.err_type() {
        ParseErrorType::UnexpectedEOF => K::UnexpectedEnd,
        ParseErrorType::MissingToken(token, why) => {
            at = before(at, script);
            if token == "," && why.contains("function call") {
                K::MissingInCall
            } else if token == "," && why.contains("array") {
                K::MissingInList
            } else {
                K::MissingToken(token.clone())
            }
        }
        ParseErrorType::ExprExpected(_) => K::ExpressionExpected,
        ParseErrorType::VariableUndefined(name) => K::UndefinedVariable(name.clone()),
        ParseErrorType::Reserved(word) => K::Reserved(word.clone()),
        ParseErrorType::AssignmentToConstant(name) => K::Constant(name.clone()),
        ParseErrorType::FnDuplicatedDefinition(name, _) => K::DuplicateFunction(name.clone()),
        ParseErrorType::LoopBreak => K::BreakOutsideLoop,
        ParseErrorType::ExprTooDeep => K::TooDeep,
        ParseErrorType::BadInput(LexError::UnterminatedString) => K::UnterminatedString,
        ParseErrorType::BadInput(LexError::UnexpectedInput(what)) => K::Unexpected(what.clone()),
        ParseErrorType::BadInput(LexError::ImproperSymbol(word, _))
            if word.chars().all(char::is_alphanumeric) =>
        {
            K::Reserved(word.clone())
        }
        other => K::Other(other.to_string()),
    };
    Problem { place: at, kind }
}

/// The line of an error raised while running: the deepest call, so the line
/// of `launch(…)` in a function rather than the one calling it.
pub fn error_line(error: &EvalAltResult) -> Option<usize> {
    match error {
        EvalAltResult::ErrorInFunctionCall(_, _, inner, at) => {
            error_line(inner).or_else(|| at.line())
        }
        other => other.position().line(),
    }
}

impl Problem {
    /// « parenthèse fermante manquante »: what is wrong, in one line.
    pub fn message(&self, i18n: &I18n) -> String {
        let t = |id: &str| i18n.t(id);
        let ta = |id: &str, args: &[(&str, &str)]| i18n.t_args(id, args);
        match &self.kind {
            ProblemKind::Empty => t("macro-check-empty"),
            ProblemKind::MissingToken(token) => match token.as_str() {
                ")" => t("macro-check-missing-paren"),
                "}" => t("macro-check-missing-brace"),
                "]" => t("macro-check-missing-bracket"),
                ";" => t("macro-check-missing-semicolon"),
                other => ta("macro-check-missing", &[("token", other)]),
            },
            ProblemKind::MissingInCall => t("macro-check-missing-in-call"),
            ProblemKind::MissingInList => t("macro-check-missing-in-list"),
            ProblemKind::UnterminatedString => t("macro-check-string"),
            ProblemKind::UnexpectedEnd => t("macro-check-end"),
            ProblemKind::Unexpected(what) => ta("macro-check-unexpected", &[("what", &cut(what))]),
            ProblemKind::ExpressionExpected => t("macro-check-expression"),
            ProblemKind::UndefinedVariable(name) => {
                ta("macro-check-variable", &[("name", &cut(name))])
            }
            ProblemKind::Reserved(word) => ta("macro-check-reserved", &[("word", &cut(word))]),
            ProblemKind::Constant(name) => ta("macro-check-constant", &[("name", &cut(name))]),
            ProblemKind::DuplicateFunction(name) => {
                ta("macro-check-duplicate-function", &[("name", &cut(name))])
            }
            ProblemKind::BreakOutsideLoop => t("macro-check-break"),
            ProblemKind::TooDeep => t("macro-check-deep"),
            ProblemKind::Other(english) => english.clone(),
            ProblemKind::WrongCount { function } => ta(
                "macro-check-count",
                &[("forms", &function.signatures().join(", "))],
            ),
            ProblemKind::WrongType {
                function,
                expected,
                found,
            } => ta(
                "macro-check-type",
                &[
                    ("function", function),
                    ("expected", &t(expected_id(*expected))),
                    ("found", &t(found_id(*found))),
                ],
            ),
            ProblemKind::Combo { text, error } => {
                let text = cut(text);
                match error {
                    KeyError::Empty => t("macro-check-key-empty"),
                    KeyError::Unknown {
                        key,
                        suggestion: Some(suggestion),
                    } => ta(
                        "macro-check-key-suggestion",
                        &[("key", &cut(key)), ("suggestion", suggestion)],
                    ),
                    KeyError::Unknown { key, .. } => {
                        ta("macro-check-key-unknown", &[("key", &cut(key))])
                    }
                    KeyError::TooManyKeys => ta("macro-check-key-many", &[("combo", &text)]),
                    KeyError::System => ta("macro-check-key-system", &[("combo", &text)]),
                    KeyError::Flair => ta("macro-check-key-flair", &[("combo", &text)]),
                }
            }
            ProblemKind::KeyRepeat => t("macro-check-repeat"),
            ProblemKind::WaitTime => t("macro-check-wait"),
            ProblemKind::ArgumentName => t("macro-check-argument-name"),
            ProblemKind::ArgumentValue => t("macro-check-argument-value"),
            ProblemKind::ArgumentConflict(name) => {
                ta("macro-check-argument-conflict", &[("name", &cut(name))])
            }
            ProblemKind::TooManyArguments => ta(
                "macro-check-arguments",
                &[("max", &catalog::MAX_ARGUMENTS.to_string())],
            ),
            ProblemKind::UnknownFunction {
                name,
                suggestion: Some(suggestion),
            } => ta(
                "macro-check-function-suggestion",
                &[("name", &cut(name)), ("suggestion", suggestion)],
            ),
            ProblemKind::UnknownFunction { name, .. } => {
                ta("macro-check-function", &[("name", &cut(name))])
            }
            ProblemKind::UnknownApp(name) => ta("macro-check-app", &[("name", &cut(name))]),
            ProblemKind::UnknownSnippet(name) => ta("macro-check-snippet", &[("name", &cut(name))]),
        }
    }

    /// « Ligne 4 : parenthèse fermante manquante ».
    pub fn line_message(&self, i18n: &I18n) -> String {
        i18n.t_args(
            "macro-line-message",
            &[
                ("line", &self.place.line.to_string()),
                ("message", &self.message(i18n)),
            ],
        )
    }
}

/// A piece of the script short enough for a line of the interface.
fn cut(text: &str) -> String {
    const MAX: usize = 40;
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() <= MAX && line.len() == text.len() {
        return text.to_owned();
    }
    let start: String = line.chars().take(MAX).collect();
    format!("{start}…")
}

fn expected_id(kind: Type) -> &'static str {
    match kind {
        Type::Combo => "macro-type-combo",
        Type::Text => "macro-type-text",
        Type::Integer => "macro-type-integer",
        Type::List => "macro-type-list",
    }
}

fn found_id(found: Literal) -> &'static str {
    match found {
        Literal::Text => "macro-type-text",
        Literal::Integer => "macro-type-number",
        Literal::Decimal => "macro-type-decimal",
        Literal::Bool => "macro-type-bool",
        Literal::Char => "macro-type-char",
        Literal::List => "macro-type-list",
        Literal::Map => "macro-type-map",
        Literal::Nothing => "macro-type-nothing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::settings::hotkey::Hotkey;
    use proptest::prelude::*;

    /// Errors and warnings of a script, as shown in French.
    fn shown(script: &str) -> (Vec<String>, Vec<String>) {
        let i18n = I18n::new(Lang::Fr);
        let hotkey = Hotkey::parse("Alt+Space").expect("valid");
        let hotkey = KeyCombo::from_hotkey(&hotkey).expect("a key");
        let cx = Context {
            hotkey: Some(&hotkey),
            app: Some(&|name| name == "Firefox"),
            snippet: Some(&|name| {
                (name == "Relance").then(|| {
                    "{argument name=\"client\"} {argument} {argument options=\"a, b\"}".to_owned()
                })
            }),
        };
        let report = Checker::new().check(script, &cx);
        let lines = |problems: &[Problem]| problems.iter().map(|p| p.line_message(&i18n)).collect();
        (lines(&report.errors), lines(&report.warnings))
    }

    fn error(script: &str) -> String {
        let (errors, _) = shown(script);
        errors.first().cloned().unwrap_or_default()
    }

    const TICKET: &str = r#"// Ouvre un nouveau ticket pour un client
let client = arg("client");
launch("Firefox");
key("ctrl+t");
paste(`suivi.exemple.fr/new?client=${url_encode(client)}`);
key("enter");
wait(1500);
for i in 0..3 {
    key("tab");
}
"#;

    #[test]
    fn a_valid_script_has_no_problem() {
        assert_eq!(shown(TICKET), (vec![], vec![]));
        let report = Checker::new().check(TICKET, &Context::default());
        assert_eq!(
            report.arguments,
            [Argument {
                key: ArgumentKey::Named("client".into()),
                default: None,
                choices: vec![]
            }]
        );
        // Variables may have accents; functions of the script, methods and
        // properties are known.
        let script = "fn salut(nom) { `Bonjour ${nom}` }\nlet prénom = \"a\";\n\
                      prénom.trim();\npaste(salut(prénom.to_upper()));\n\
                      if prénom.len > 3 && prénom.contains(\"x\") { prénom.paste(); }\n\
                      print(type_of(prénom));";
        assert_eq!(shown(script), (vec![], vec![]));
    }

    #[test]
    fn syntax_errors_are_translated_with_their_line() {
        for (script, expected) in [
            (
                "key(\"a\";",
                "Ligne 1 : virgule ou parenthèse fermante manquante",
            ),
            ("let a = (1 + 2;", "Ligne 1 : parenthèse fermante manquante"),
            (
                "if true {\n key(\"a\");",
                "Ligne 2 : accolade fermante } manquante",
            ),
            (
                "let a = [1, 2;",
                "Ligne 1 : virgule ou crochet fermant manquant",
            ),
            // Seen by Rhai at the next word, two lines below.
            (
                "key(\"a\")\n// suite\nkey(\"b\");",
                "Ligne 1 : point-virgule manquant",
            ),
            (
                "\nlet a = \"abc;\nkey(a);",
                "Ligne 2 : guillemet fermant manquant",
            ),
            (
                "paste(nom);",
                "Ligne 1 : la variable « nom » n'est pas déclarée (let nom = …)",
            ),
            ("let match = 1;", "Ligne 1 : « match » est un mot réservé"),
            ("eval(\"1\");", "Ligne 1 : « eval » est un mot réservé"),
            (
                "import \"x\" as y;",
                "Ligne 1 : « import » est un mot réservé",
            ),
            (
                "const A = 1; A = 2;",
                "Ligne 1 : « A » est une constante, sa valeur ne change pas",
            ),
            (
                "break;",
                "Ligne 1 : break et continue ne vont que dans une boucle",
            ),
            ("// rien\n\n", "Ligne 1 : le script est vide"),
            ("", "Ligne 1 : le script est vide"),
        ] {
            assert_eq!(error(script), expected, "{script}");
        }
    }

    #[test]
    fn calls_of_flair_functions_are_checked() {
        for (script, expected) in [
            (
                "key(\"ctlr+t\");",
                "Ligne 1 : la touche « ctlr » n'existe pas, voulez-vous dire « ctrl » ?",
            ),
            (
                "key(\"maj+a\");",
                "Ligne 1 : la touche « maj » n'existe pas",
            ),
            ("key(\"\");", "Ligne 1 : la combinaison est vide"),
            (
                "key(\"a+b\");",
                "Ligne 1 : « a+b » : une seule touche, avec ses modificateurs",
            ),
            (
                "key(\"super+l\");",
                "Ligne 1 : « super+l » : le système ne laisse aucune application la simuler",
            ),
            (
                "key(\"alt+space\");",
                "Ligne 1 : « alt+space » est le raccourci de Flair, il arrêterait la macro",
            ),
            (
                "key(12);",
                "Ligne 1 : key attend une combinaison de touches, pas un nombre",
            ),
            (
                "paste(12);",
                "Ligne 1 : paste attend un texte, pas un nombre",
            ),
            (
                "wait(1.5);",
                "Ligne 1 : wait attend un nombre entier, pas un nombre à virgule",
            ),
            ("key();", "Ligne 1 : s'écrit key(combo), key(combo, n)"),
            ("hour(2);", "Ligne 1 : s'écrit hour()"),
            (
                "key(\"tab\", 101);",
                "Ligne 1 : une touche se répète de 1 à 100 fois",
            ),
            (
                "key(\"tab\", 0);",
                "Ligne 1 : une touche se répète de 1 à 100 fois",
            ),
            ("wait(5);", "Ligne 1 : une attente dure de 10 ms à 5 min"),
            ("wait(-100);", "Ligne 1 : une attente dure de 10 ms à 5 min"),
            // Inside functions, strings and blocks too.
            (
                "fn f() {\n  if true { wait(1); }\n}\nf();",
                "Ligne 2 : une attente dure de 10 ms à 5 min",
            ),
            (
                "let a = 1;\npaste(`a ${calc(a, 2)}`);",
                "Ligne 2 : s'écrit calc(expression)",
            ),
        ] {
            assert_eq!(error(script), expected, "{script}");
        }
        // Computed values are checked when running.
        let script =
            "let n = 500;\nkey(\"tab\", n);\nlet c = \"x\" + \"y\";\nkey(c);\nwait(n * 0);";
        assert_eq!(shown(script), (vec![], vec![]));
        // A function of the script replaces Flair's.
        assert_eq!(shown("fn wait(a, b) { a }\nwait(1, 2);"), (vec![], vec![]));
    }

    #[test]
    fn unknown_names_are_warnings() {
        let warning = |script: &str| {
            let (errors, warnings) = shown(script);
            assert_eq!(errors, Vec::<String>::new(), "{script}");
            warnings.first().cloned().unwrap_or_default()
        };
        assert_eq!(
            // Rhai has a `keys()`, for maps.
            warning("wait(10);\nkeys(\"tab\");"),
            "Ligne 2 : keys() n'existe pas, voulez-vous dire key() ?"
        );
        assert_eq!(warning("zorglub();"), "Ligne 1 : zorglub() n'existe pas");
        assert_eq!(
            warning("let a = \"x\"; paste(a.to_uper());"),
            "Ligne 1 : to_uper() n'existe pas, voulez-vous dire to_upper() ?"
        );
        assert_eq!(
            warning("if !focus(\"Spotify\") { wait(10); }"),
            "Ligne 1 : « Spotify » est introuvable sur ce PC"
        );
        assert_eq!(
            warning("paste_snippet(\"Signature\");"),
            "Ligne 1 : aucun snippet ne s'appelle « Signature »"
        );
        assert_eq!(warning("launch(\"Firefox\", 5);"), "");
        assert_eq!(
            warning(
                "let m = #{ a: 1 };\nfor k in keys(m) { paste(k); }\nfor k in m.keys() { paste(k); }"
            ),
            ""
        );
        assert_eq!(
            warning("let s = max(1, 2); print(abs(-3)); let t = len(\"a\");"),
            ""
        );
    }

    #[test]
    fn arguments_are_found_once_with_their_choices() {
        let script = "let t = arg(\"ton\");\npaste(arg(\"ton\", [\"poli\", \"neutre\"]));\n\
                      fn f() { arg(\"nom\", \"Camille\") }\npaste(f() + t);";
        let report = Checker::new().check(script, &Context::default());
        assert_eq!(report.errors, []);
        assert_eq!(
            report.arguments,
            [
                Argument {
                    key: ArgumentKey::Named("ton".into()),
                    default: None,
                    choices: vec!["poli".into(), "neutre".into()]
                },
                Argument {
                    key: ArgumentKey::Named("nom".into()),
                    default: Some("Camille".into()),
                    choices: vec![]
                }
            ]
        );
        for (script, expected) in [
            (
                "let n = \"a\"; arg(n);",
                "Ligne 1 : le nom d'un argument s'écrit entre guillemets",
            ),
            (
                "\"a\".arg();",
                "Ligne 1 : le nom d'un argument s'écrit entre guillemets",
            ),
            (
                "arg(\"a\", date(\"yyyy\"));",
                "Ligne 1 : la valeur par défaut et les choix d'un argument s'écrivent \
                 entre guillemets : ils sont demandés avant de jouer la macro",
            ),
            (
                "arg(\"a\", \"x\");\narg(\"a\", \"y\");",
                "Ligne 2 : l'argument « a » a deux valeurs par défaut ou listes différentes",
            ),
            (
                "arg(\"a\"); arg(\"b\"); arg(\"c\");\narg(\"a\"); arg(\"d\");",
                "Ligne 2 : 3 arguments au plus, ceux des snippets collés compris",
            ),
        ] {
            assert_eq!(error(script), expected, "{script}");
        }
    }

    #[test]
    fn arguments_of_pasted_snippets_count() {
        // `client` is shared; the two unnamed ones are their own.
        assert_eq!(error("paste_snippet(\"Relance\");\narg(\"client\");"), "");
        assert_eq!(
            error("paste_snippet(\"Relance\");\narg(\"autre\");"),
            "Ligne 2 : 3 arguments au plus, ceux des snippets collés compris"
        );
        // Its text alone asks nothing.
        assert_eq!(
            error("paste(snippet(\"Relance\"));\narg(\"a\"); arg(\"b\"); arg(\"c\");"),
            ""
        );
    }

    #[test]
    fn every_message_exists_in_both_languages() {
        let f = catalog::get("key").expect("key");
        let combo = |error| ProblemKind::Combo {
            text: "x".into(),
            error,
        };
        let name = || "x".to_owned();
        let mut kinds = vec![
            ProblemKind::Empty,
            ProblemKind::MissingToken(",".into()),
            ProblemKind::MissingToken(")".into()),
            ProblemKind::MissingToken("}".into()),
            ProblemKind::MissingToken("]".into()),
            ProblemKind::MissingToken(";".into()),
            ProblemKind::MissingInCall,
            ProblemKind::MissingInList,
            ProblemKind::UnterminatedString,
            ProblemKind::UnexpectedEnd,
            ProblemKind::Unexpected(name()),
            ProblemKind::ExpressionExpected,
            ProblemKind::UndefinedVariable(name()),
            ProblemKind::Reserved(name()),
            ProblemKind::Constant(name()),
            ProblemKind::DuplicateFunction(name()),
            ProblemKind::BreakOutsideLoop,
            ProblemKind::TooDeep,
            ProblemKind::WrongCount { function: f },
            combo(KeyError::Empty),
            combo(KeyError::TooManyKeys),
            combo(KeyError::System),
            combo(KeyError::Flair),
            combo(KeyError::Unknown {
                key: name(),
                suggestion: None,
            }),
            combo(KeyError::Unknown {
                key: name(),
                suggestion: Some("ctrl"),
            }),
            ProblemKind::KeyRepeat,
            ProblemKind::WaitTime,
            ProblemKind::ArgumentName,
            ProblemKind::ArgumentValue,
            ProblemKind::ArgumentConflict(name()),
            ProblemKind::TooManyArguments,
            ProblemKind::UnknownFunction {
                name: name(),
                suggestion: None,
            },
            ProblemKind::UnknownFunction {
                name: name(),
                suggestion: Some(name()),
            },
            ProblemKind::UnknownApp(name()),
            ProblemKind::UnknownSnippet(name()),
        ];
        for expected in [Type::Combo, Type::Text, Type::Integer, Type::List] {
            for found in [
                Literal::Text,
                Literal::Integer,
                Literal::Decimal,
                Literal::Bool,
                Literal::Char,
                Literal::List,
                Literal::Map,
                Literal::Nothing,
            ] {
                kinds.push(ProblemKind::WrongType {
                    function: "key",
                    expected,
                    found,
                });
            }
        }
        for lang in [Lang::Fr, Lang::En] {
            let i18n = I18n::new(lang);
            for kind in &kinds {
                let problem = Problem {
                    place: Place { line: 4, column: 1 },
                    kind: kind.clone(),
                };
                let text = problem.line_message(&i18n);
                assert!(
                    !text.contains("macro-") && !text.contains("{$") && text.contains('4'),
                    "{lang:?}: {text}"
                );
            }
        }
    }

    #[test]
    fn running_errors_point_to_the_deepest_line() {
        let mut engine = engine::base();
        engine.register_fn("launch", |_: &str| -> Result<(), Box<EvalAltResult>> {
            Err("no window".into())
        });
        let error = engine
            .run("fn f() {\n  launch(\"X\");\n}\nlet a = 1;\nf();")
            .expect_err("stops");
        assert_eq!(error_line(&error), Some(2));
    }

    #[test]
    fn the_longest_script_is_checked_quickly() {
        let mut script = String::new();
        while script.len() < 65_000 {
            script.push_str("if active_app() == \"x\" { key(\"ctrl+t\"); paste(`a ${1 + 2}`); }\n");
        }
        let start = std::time::Instant::now();
        let report = Checker::new().check(&script, &Context::default());
        assert_eq!(report.errors, []);
        // 50 ms in release; loose bound for debug builds.
        let elapsed = start.elapsed().as_millis();
        assert!(
            elapsed < if cfg!(debug_assertions) { 2000 } else { 50 },
            "{elapsed} ms"
        );
    }

    proptest! {
        #[test]
        fn any_text_is_checked_without_panicking(text in ".{0,200}") {
            let report = Checker::new().check(&text, &Context::default());
            for problem in report.errors.iter().chain(&report.warnings) {
                prop_assert!(problem.place.line >= 1 && problem.place.column >= 1);
            }
        }

        #[test]
        fn any_mix_of_tokens_is_checked_without_panicking(
            tokens in prop::collection::vec(prop::sample::select(vec![
                "key", "arg", "(", ")", "{", "}", "[", "]", "\"a\"", "`x ${", "`", ",", ";",
                ".", "1", "-", "let", "a", "=", "if", "fn", "for", "in", "switch", "=>", "try",
                "catch", "#{", ":", "|", "\n", " ", "//", "/*", "'b'", "wait", "paste",
            ]), 0..60)
        ) {
            let _ = Checker::new().check(&tokens.concat(), &Context::default());
        }
    }
}
