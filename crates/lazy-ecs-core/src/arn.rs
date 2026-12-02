#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    pub arn: String,
    pub name: String,
}

#[must_use]
pub fn extract_name_from_arn(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, name)| name)
}

#[must_use]
pub fn task_id(task_arn: &str) -> &str {
    extract_name_from_arn(task_arn)
}

#[must_use]
pub fn short_task_id(task_arn: &str) -> String {
    extract_task_id(task_arn, 8)
}

#[must_use]
pub fn extract_task_id(task_arn: &str, length: usize) -> String {
    let id = task_id(task_arn);
    if length == 0 {
        return id.to_owned();
    }
    id.chars().take(length).collect()
}

#[must_use]
pub fn extract_task_def_family(task_def_arn: &str) -> &str {
    let name = extract_name_from_arn(task_def_arn);
    name.split_once(':').map_or(name, |(family, _)| family)
}

#[must_use]
pub fn extract_task_def_revision(task_def_arn: &str) -> &str {
    task_def_arn
        .rsplit_once(':')
        .map_or(task_def_arn, |(_, revision)| revision)
}

#[must_use]
pub fn account_id(arn: &str) -> Option<&str> {
    let mut fields = arn.splitn(6, ':');
    let (Some("arn"), Some(_partition), Some(_service), Some(_region), Some(account), Some(_)) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return None;
    };
    (!account.is_empty()).then_some(account)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_name_from_arn() {
        let cases = [
            (
                "arn:aws:ecs:us-east-1:123456789012:cluster/production",
                "production",
            ),
            (
                "arn:aws:ecs:us-east-1:123456789012:service/production/web-api",
                "web-api",
            ),
            (
                "arn:aws:ecs:us-east-1:123456789012:task/production/abc123def456",
                "abc123def456",
            ),
            ("just-a-name", "just-a-name"),
            ("trailing/", ""),
        ];
        for (arn, name) in cases {
            assert_eq!(extract_name_from_arn(arn), name, "{arn}");
        }
    }

    #[test]
    fn task_ids_are_cut_by_characters_not_bytes() {
        let cases = [
            (
                "arn:aws:ecs:r:1:task/c/abc123def456",
                "abc123def456",
                "abc123de",
            ),
            ("short", "short", "short"),
            (
                "c/タスクタスクタスクタスク",
                "タスクタスクタスクタスク",
                "タスクタスクタス",
            ),
            ("c/ééééééééé", "ééééééééé", "éééééééé"),
            ("", "", ""),
        ];
        for (arn, full, short) in cases {
            assert_eq!(task_id(arn), full, "{arn}");
            assert_eq!(short_task_id(arn), short, "{arn}");
            assert_eq!(extract_task_id(arn, 8), short, "{arn}");
        }
    }

    #[test]
    fn extract_task_id_takes_length_characters_and_zero_means_all() {
        let arn = "c/タスクabc123456789";
        let cases = [
            (0, "タスクabc123456789"),
            (1, "タ"),
            (12, "タスクabc123456"),
            (100, "タスクabc123456789"),
        ];
        for (length, expected) in cases {
            assert_eq!(extract_task_id(arn, length), expected, "{length}");
        }
    }

    #[test]
    fn task_definition_family_and_revision() {
        let cases = [
            (
                "arn:aws:ecs:us-east-1:123456789012:task-definition/web:12",
                "web",
                "12",
            ),
            ("web:12", "web", "12"),
            ("web", "web", "web"),
            ("a/b:c:d", "b", "d"),
            ("", "", ""),
        ];
        for (arn, family, revision) in cases {
            assert_eq!(extract_task_def_family(arn), family, "{arn}");
            assert_eq!(extract_task_def_revision(arn), revision, "{arn}");
        }
    }

    #[test]
    fn account_id_is_the_fifth_field_of_an_arn() {
        let cases = [
            (
                "arn:aws:ecs:us-east-1:123456789012:task/c/abc",
                Some("123456789012"),
            ),
            (
                "arn:aws-cn:ecs:cn-north-1:123456789012:task/c/abc",
                Some("123456789012"),
            ),
            (
                "arn:aws-us-gov:ecs:us-gov-west-1:123456789012:task/c/abc",
                Some("123456789012"),
            ),
            ("arn:aws:s3:::bucket/key", None),
            ("arn:aws:ecs:us-east-1:123456789012", None),
            ("arn:aws:ecs:us-east-1:123456789012:", Some("123456789012")),
            ("not-an-arn", None),
            ("ARN:aws:ecs:r:1:task/c/a", None),
            ("", None),
        ];
        for (arn, expected) in cases {
            assert_eq!(account_id(arn), expected, "{arn}");
        }
    }
}
