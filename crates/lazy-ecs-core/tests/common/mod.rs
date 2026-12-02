use std::fs;
use std::path::Path;

use serde_json::Value;

#[derive(Debug)]
pub struct Case {
    pub function: String,
    pub args: Vec<Value>,
    pub expected: Value,
}

/// # Panics
///
/// When the case file is missing or malformed.
pub fn load_cases(module: &str) -> Vec<Case> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("conformance")
        .join(format!("{module}.jsonl"));
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    text.lines().map(parse_case).collect()
}

fn parse_case(line: &str) -> Case {
    let value: Value = serde_json::from_str(line).unwrap_or_else(|err| panic!("{line}: {err}"));
    let function = value["fn"]
        .as_str()
        .unwrap_or_else(|| panic!("no fn in {line}"))
        .to_owned();
    let args = value["args"]
        .as_array()
        .unwrap_or_else(|| panic!("no args in {line}"))
        .clone();
    let expected = value
        .get("ok")
        .or_else(|| value.get("err"))
        .cloned()
        .unwrap_or(Value::Null);
    Case {
        function,
        args,
        expected,
    }
}

/// # Panics
///
/// When the argument is absent or not a string.
pub fn str_arg(case: &Case, index: usize) -> &str {
    case.args
        .get(index)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{}: argument {index} is not a string", case.function))
}

#[expect(
    clippy::print_stdout,
    reason = "the summary line must show in nextest --no-capture output"
)]
/// # Panics
///
/// When any case differs from the recorded value.
pub fn replay(module: &str, run: impl Fn(&Case) -> Value) {
    let cases = load_cases(module);
    let differences: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let actual = run(case);
            (actual != case.expected).then(|| {
                format!(
                    "{}({:?}): expected {}, got {actual}",
                    case.function, case.args, case.expected
                )
            })
        })
        .collect();
    let summary = format!(
        "{module}: {} compared, {} differences",
        cases.len(),
        differences.len()
    );
    println!("{summary}");
    assert!(
        differences.is_empty(),
        "{summary}\n{}",
        differences.join("\n")
    );
}
