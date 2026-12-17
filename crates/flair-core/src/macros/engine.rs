//! The Rhai engine of the macros, without Flair's functions: what a script
//! can be written with, and its limits. The checks ([`super::check`]) and
//! the runtime (`flair-providers`) share it. Created for a check or a run,
//! then dropped: nothing stays in memory.

use std::any::TypeId;

use rhai::packages::{
    ArithmeticPackage, BasicArrayPackage, BasicIteratorPackage, BasicMapPackage, BasicMathPackage,
    CorePackage, LogicPackage, MoreStringPackage, Package,
};
use rhai::{Dynamic, Engine, ImmutableString, OptimizationLevel};

use super::check::Literal;

/// Nested calls.
pub const MAX_CALL_LEVELS: usize = 32;
/// Longest text built by a script, in bytes.
pub const MAX_STRING_BYTES: usize = 1024 * 1024;
pub const MAX_ARRAY_ITEMS: usize = 100_000;
pub const MAX_MAP_ENTRIES: usize = 10_000;
/// Nested expressions and blocks, at the top level and in functions.
const MAX_DEPTH: usize = 64;

/// The language alone: no file, network nor process, no `eval`, no
/// `import`, variables declared before use.
pub fn base() -> Engine {
    let mut engine = Engine::new_raw();
    // Nothing is evaluated nor removed while compiling: the checks see the
    // script as it is written.
    engine.set_optimization_level(OptimizationLevel::None);
    CorePackage::new().register_into_engine(&mut engine);
    LogicPackage::new().register_into_engine(&mut engine);
    ArithmeticPackage::new().register_into_engine(&mut engine);
    MoreStringPackage::new().register_into_engine(&mut engine);
    BasicArrayPackage::new().register_into_engine(&mut engine);
    BasicMapPackage::new().register_into_engine(&mut engine);
    BasicIteratorPackage::new().register_into_engine(&mut engine);
    BasicMathPackage::new().register_into_engine(&mut engine);
    engine.disable_symbol("eval");
    engine.set_strict_variables(true);
    engine.set_max_call_levels(MAX_CALL_LEVELS);
    engine.set_max_expr_depths(MAX_DEPTH, MAX_DEPTH);
    engine.set_max_string_size(MAX_STRING_BYTES);
    engine.set_max_array_size(MAX_ARRAY_ITEMS);
    engine.set_max_map_size(MAX_MAP_ENTRIES);
    // Never the standard output nor the logs: the runtime sends them to the
    // console of a trial.
    engine.on_print(|_| {});
    engine.on_debug(|_, _, _| {});
    engine
}

/// Functions the engine handles itself, in no package.
const BUILTIN: &[&str] = &[
    "print",
    "debug",
    "type_of",
    "call",
    "curry",
    "Fn",
    "is_shared",
    "is_def_var",
    "is_def_fn",
];

/// Names of the functions Rhai gives, sorted, without the operators.
pub fn function_names(engine: &Engine) -> Vec<String> {
    let mut names = engine.collect_fn_metadata(
        None,
        |f| {
            let name = f.metadata.name.as_str();
            name.chars()
                .all(|c| c.is_alphanumeric() || c == '_')
                .then(|| name.to_owned())
        },
        true,
    );
    names.extend(BUILTIN.iter().map(|n| (*n).to_owned()));
    names.sort_unstable();
    names.dedup();
    names
}

/// Whether a Rhai function with this name takes these values (`None`:
/// computed, any type).
pub fn accepts(engine: &Engine, name: &str, values: &[Option<Literal>]) -> bool {
    BUILTIN.contains(&name)
        || !engine
            .collect_fn_metadata(
                None,
                |f| {
                    let types = &f.metadata.param_types;
                    let fits = f.metadata.name == name
                        && f.metadata.num_params == values.len()
                        && (types.is_empty()
                            || types.iter().zip(values).all(|(t, v)| takes(*t, *v)));
                    fits.then_some(())
                },
                true,
            )
            .is_empty()
}

fn takes(kind: TypeId, value: Option<Literal>) -> bool {
    let Some(value) = value else {
        return true;
    };
    let own = match value {
        Literal::Text => TypeId::of::<ImmutableString>(),
        Literal::Integer => TypeId::of::<rhai::INT>(),
        Literal::Decimal => TypeId::of::<rhai::FLOAT>(),
        Literal::Bool => TypeId::of::<bool>(),
        Literal::Char => TypeId::of::<char>(),
        Literal::List => TypeId::of::<rhai::Array>(),
        Literal::Map => TypeId::of::<rhai::Map>(),
        Literal::Nothing => TypeId::of::<()>(),
    };
    kind == own || kind == TypeId::of::<Dynamic>()
}
