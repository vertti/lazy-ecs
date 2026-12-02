use std::fs;
use std::path::Path;

use serde_json::Value;

#[derive(Debug)]
pub struct Case {
    pub function: String,
    pub args: Vec<Value>,
    pub expected: Result<Value, String>,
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
    let expected = match (value.get("ok"), value.get("err")) {
        (Some(ok), None) => Ok(ok.clone()),
        (None, Some(Value::String(class))) => Err(class.clone()),
        _ => panic!("exactly one of ok and err (a string) is required in {line}"),
    };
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

/// # Errors
///
/// With the summary and every difference when the corpus is empty or a case differs.
pub fn compare(
    module: &str,
    cases: &[Case],
    run: impl Fn(&Case) -> Result<Value, String>,
) -> Result<String, String> {
    let differences: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let actual = run(case);
            (actual != case.expected).then(|| {
                format!(
                    "{}({:?}): expected {:?}, got {actual:?}",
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
    if cases.is_empty() {
        return Err(format!("{summary}\nthe case file has no cases"));
    }
    if differences.is_empty() {
        Ok(summary)
    } else {
        Err(format!("{summary}\n{}", differences.join("\n")))
    }
}

#[expect(
    clippy::print_stdout,
    reason = "the summary line must show in nextest --no-capture output"
)]
/// # Panics
///
/// When the corpus is empty or any case differs.
pub fn replay(module: &str, run: impl Fn(&Case) -> Result<Value, String>) {
    match compare(module, &load_cases(module), run) {
        Ok(summary) => println!("{summary}"),
        Err(failure) => panic!("{failure}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(expected: Result<Value, String>) -> Case {
        Case {
            function: "f".to_owned(),
            args: Vec::new(),
            expected,
        }
    }

    #[test]
    fn an_expected_exception_differs_from_a_returned_value_of_the_same_text() {
        let parsed = parse_case(r#"{"fn":"f","args":[],"err":"ValueError"}"#);
        assert_eq!(parsed.expected, Err("ValueError".to_owned()));
        let failure = compare("m", &[parsed], |_| {
            Ok(Value::String("ValueError".to_owned()))
        });
        assert!(failure.is_err_and(|text| text.starts_with("m: 1 compared, 1 differences")));
    }

    #[test]
    fn matching_values_and_exceptions_pass() {
        let cases = [case(Ok(Value::from(1))), case(Err("KeyError".to_owned()))];
        let result = compare("m", &cases, |c| c.expected.clone());
        assert_eq!(result, Ok("m: 2 compared, 0 differences".to_owned()));
    }

    #[test]
    fn an_empty_corpus_fails() {
        let result = compare("m", &[], |c| c.expected.clone());
        assert!(result.is_err_and(|text| text.starts_with("m: 0 compared, 0 differences")));
    }

    #[test]
    fn a_line_with_both_or_neither_key_is_rejected() {
        for line in [
            r#"{"fn":"f","args":[],"ok":1,"err":"E"}"#,
            r#"{"fn":"f","args":[]}"#,
        ] {
            assert!(
                std::panic::catch_unwind(|| parse_case(line)).is_err(),
                "{line}"
            );
        }
    }
}
