use lazy_ecs_core::container::{environment_variables, port_mappings, secrets, volume_mounts};
use lazy_ecs_core::taskdef::{ContainerDefinition, TaskDefinition};
use ratatui::text::{Line, Span};

use super::text::{Lines, TextScreen};
use crate::app::ScreenId;
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContainerView {
    Environment,
    Secrets,
    Ports,
    Volumes,
}

pub(crate) fn screen(
    id: ScreenId,
    view: ContainerView,
    container: &ContainerDefinition,
    definition: &TaskDefinition,
) -> TextScreen {
    let (noun, lines) = match view {
        ContainerView::Environment => ("environment", environment_lines(container)),
        ContainerView::Secrets => ("secrets", secrets_lines(container)),
        ContainerView::Ports => ("ports", ports_lines(container)),
        ContainerView::Volumes => ("volumes", volumes_lines(container, definition)),
    };
    TextScreen::fixed(id, format!("{} {noun}", container.name), lines)
}

fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn empty(text: String) -> Lines {
    vec![Line::styled(text, theme::STATUS)]
}

fn framed(heading: String, body: Lines, total: String) -> Lines {
    let mut lines = vec![Line::styled(heading, theme::HEADER)];
    lines.extend(body);
    lines.push(Line::from(total));
    lines
}

fn variable_lines(name: &str, value: &str) -> Lines {
    let mut parts = value.split('\n');
    let first = parts.next().unwrap_or_default();
    let head = Line::from(vec![
        Span::styled(printable(name), theme::HEADER),
        Span::raw(format!("={}", printable(first))),
    ]);
    std::iter::once(head)
        .chain(parts.map(|part| Line::from(printable(part))))
        .collect()
}

fn environment_lines(container: &ContainerDefinition) -> Lines {
    let variables = environment_variables(container);
    if variables.is_empty() {
        return empty(format!(
            "No environment variables found for container '{}'",
            container.name
        ));
    }
    framed(
        format!("Environment variables for container '{}':", container.name),
        variables
            .iter()
            .flat_map(|(name, value)| variable_lines(name, value))
            .collect(),
        format!("Total: {} environment variables", variables.len()),
    )
}

fn secrets_lines(container: &ContainerDefinition) -> Lines {
    let rows = secrets(container);
    if rows.is_empty() {
        return empty(format!(
            "No secrets configured for container '{}'",
            container.name
        ));
    }
    framed(
        format!(
            "Secrets for container '{}' (values not shown):",
            container.name
        ),
        rows.iter()
            .map(|row| {
                let source = row
                    .source
                    .map_or_else(String::new, |source| format!("{}: ", source.label()));
                Line::from(format!(
                    "{} → {source}{}",
                    printable(row.name),
                    printable(&row.display_name)
                ))
            })
            .collect(),
        format!("Total: {} secrets configured", rows.len()),
    )
}

fn ports_lines(container: &ContainerDefinition) -> Lines {
    let mappings = port_mappings(container);
    if mappings.is_empty() {
        return empty(format!(
            "No port mappings configured for container '{}'",
            container.name
        ));
    }
    framed(
        format!("Port mappings for container '{}':", container.name),
        mappings
            .iter()
            .map(|mapping| {
                let container_port = mapping
                    .container_port
                    .map_or_else(|| "N/A".to_owned(), |port| port.to_string());
                let host_port = mapping
                    .host_port
                    .map_or_else(|| "dynamic".to_owned(), |port| port.to_string());
                let protocol = mapping.protocol.as_deref().unwrap_or("tcp");
                Line::from(format!(
                    "Container: {container_port} → Host: {host_port} ({})",
                    printable(protocol)
                ))
            })
            .collect(),
        format!("Total: {} port mappings", mappings.len()),
    )
}

fn volumes_lines(container: &ContainerDefinition, definition: &TaskDefinition) -> Lines {
    let mounts = volume_mounts(definition, container);
    if mounts.is_empty() {
        return empty(format!(
            "No volume mounts configured for container '{}'",
            container.name
        ));
    }
    framed(
        format!("Volume mounts for container '{}':", container.name),
        mounts
            .iter()
            .flat_map(|mount| {
                let mode = if mount.read_only { "RO" } else { "RW" };
                let host_path = mount.host_path.as_deref().unwrap_or("N/A");
                [
                    Line::from(format!(
                        "Volume: {} → {} ({mode})",
                        printable(&mount.source_volume),
                        printable(&mount.container_path)
                    )),
                    Line::styled(format!("  Host path: {}", printable(host_path)), theme::DIM),
                ]
            })
            .collect(),
        format!("Total: {} volume mounts", mounts.len()),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lazy_ecs_core::taskdef::{MountPoint, PortMapping, Volume};

    use super::*;
    use crate::app::Screen as _;
    use crate::ui::testing::{render, test_context};

    fn pairs(items: &[(&str, &str)]) -> BTreeMap<String, String> {
        items
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn mapping(container: Option<i32>, host: Option<i32>, protocol: Option<&str>) -> PortMapping {
        PortMapping {
            container_port: container,
            host_port: host,
            protocol: protocol.map(str::to_owned),
            name: None,
            app_protocol: None,
            container_port_range: None,
        }
    }

    fn mount(volume: &str, path: &str, read_only: bool) -> MountPoint {
        MountPoint {
            source_volume: volume.to_owned(),
            container_path: path.to_owned(),
            read_only,
        }
    }

    fn volume(name: &str, host_path: Option<&str>) -> Volume {
        Volume {
            name: name.to_owned(),
            host_path: host_path.map(str::to_owned),
        }
    }

    fn empty_container() -> ContainerDefinition {
        ContainerDefinition {
            name: "web".to_owned(),
            image: "web:latest".to_owned(),
            cpu: None,
            memory: None,
            memory_reservation: None,
            environment: BTreeMap::new(),
            secrets: BTreeMap::new(),
            port_mappings: Vec::new(),
            mount_points: Vec::new(),
            command: None,
            entry_point: None,
            log_driver: None,
            log_options: BTreeMap::new(),
        }
    }

    fn full_container() -> ContainerDefinition {
        ContainerDefinition {
            environment: pairs(&[
                ("ZONE", "eu-west-1"),
                (
                    "DATABASE_URL",
                    "postgres://db.internal:5432/app?sslmode=require&application_name=web-service-with-a-long-name",
                ),
                ("API_KEY", "line one\nline two\tend"),
            ]),
            secrets: pairs(&[
                (
                    "DB_PASSWORD",
                    "arn:aws:secretsmanager:us-east-1:123456789012:secret:prod/db-password-AbCdEf",
                ),
                (
                    "API_TOKEN",
                    "arn:aws:ssm:us-east-1:123456789012:parameter/prod/api-token",
                ),
                ("PLAIN", "some-reference"),
            ]),
            port_mappings: vec![
                mapping(Some(80), Some(8080), Some("tcp")),
                mapping(Some(53), None, Some("udp")),
                mapping(None, Some(9000), None),
            ],
            mount_points: vec![
                mount("data", "/var/lib/app", false),
                mount("config", "/etc/app", true),
                mount("scratch", "/tmp/scratch", false),
            ],
            ..empty_container()
        }
    }

    fn definition() -> TaskDefinition {
        TaskDefinition {
            arn: String::new(),
            family: "app".to_owned(),
            revision: 1,
            cpu: None,
            memory: None,
            containers: Vec::new(),
            volumes: vec![
                volume("data", Some("/mnt/data")),
                volume("config", None),
                volume("scratch", Some("")),
            ],
        }
    }

    fn strings(lines: &Lines) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    fn open(view: ContainerView, container: &ContainerDefinition) -> TextScreen {
        screen(ScreenId::next(), view, container, &definition())
    }

    #[test]
    fn environment_lists_variables_sorted_with_a_total() {
        let lines = environment_lines(&full_container());
        assert_eq!(
            strings(&lines),
            [
                "Environment variables for container 'web':",
                "API_KEY=line one",
                "line two end",
                "DATABASE_URL=postgres://db.internal:5432/app?sslmode=require&application_name=web-service-with-a-long-name",
                "ZONE=eu-west-1",
                "Total: 3 environment variables",
            ]
        );
        assert_eq!(lines[1].spans[0].style, theme::HEADER);
        assert_eq!(lines[0].style, theme::HEADER);
    }

    #[test]
    fn environment_values_print_as_they_are_without_markup_handling() {
        let container = ContainerDefinition {
            environment: pairs(&[("BANNER", "[bold]ready[/bold]")]),
            ..empty_container()
        };
        assert_eq!(
            strings(&environment_lines(&container))[1],
            "BANNER=[bold]ready[/bold]"
        );
        let mut screen = open(ContainerView::Environment, &container);
        assert!(render(&mut screen, 80, 24).contains("\nBANNER=[bold]ready[/bold]\n"));
    }

    #[test]
    fn environment_empty_text() {
        let lines = environment_lines(&empty_container());
        assert_eq!(
            strings(&lines),
            ["No environment variables found for container 'web'"]
        );
        assert_eq!(lines[0].style, theme::STATUS);
    }

    #[test]
    fn secrets_show_source_and_reference_sorted() {
        assert_eq!(
            strings(&secrets_lines(&full_container())),
            [
                "Secrets for container 'web' (values not shown):",
                "API_TOKEN → Parameter Store: prod/api-token",
                "DB_PASSWORD → Secrets Manager: prod/db-password-AbCdEf",
                "PLAIN → some-reference",
                "Total: 3 secrets configured",
            ]
        );
    }

    #[test]
    fn secrets_empty_text() {
        assert_eq!(
            strings(&secrets_lines(&empty_container())),
            ["No secrets configured for container 'web'"]
        );
    }

    #[test]
    fn ports_fill_python_defaults_in_order() {
        assert_eq!(
            strings(&ports_lines(&full_container())),
            [
                "Port mappings for container 'web':",
                "Container: 80 → Host: 8080 (tcp)",
                "Container: 53 → Host: dynamic (udp)",
                "Container: N/A → Host: 9000 (tcp)",
                "Total: 3 port mappings",
            ]
        );
    }

    #[test]
    fn ports_empty_text() {
        assert_eq!(
            strings(&ports_lines(&empty_container())),
            ["No port mappings configured for container 'web'"]
        );
    }

    #[test]
    fn volumes_show_mode_and_an_indented_dim_host_path() {
        let lines = volumes_lines(&full_container(), &definition());
        assert_eq!(
            strings(&lines),
            [
                "Volume mounts for container 'web':",
                "Volume: data → /var/lib/app (RW)",
                "  Host path: /mnt/data",
                "Volume: config → /etc/app (RO)",
                "  Host path: N/A",
                "Volume: scratch → /tmp/scratch (RW)",
                "  Host path: N/A",
                "Total: 3 volume mounts",
            ]
        );
        assert_eq!(lines[2].style, theme::DIM);
    }

    #[test]
    fn volumes_empty_text() {
        assert_eq!(
            strings(&volumes_lines(&empty_container(), &definition())),
            ["No volume mounts configured for container 'web'"]
        );
    }

    #[test]
    fn the_title_names_the_container_and_the_view() {
        let container = full_container();
        let titles = [
            (ContainerView::Environment, "web environment"),
            (ContainerView::Secrets, "web secrets"),
            (ContainerView::Ports, "web ports"),
            (ContainerView::Volumes, "web volumes"),
        ];
        for (view, title) in titles {
            assert_eq!(open(view, &container).title(), title);
        }
    }

    #[test]
    fn a_screen_renders_its_text_without_a_request() {
        let mut screen = open(ContainerView::Ports, &full_container());
        assert_eq!(screen.on_enter(&test_context()), Vec::new());
        assert!(render(&mut screen, 80, 24).contains("Container: 53 → Host: dynamic (udp)"));
    }

    #[test]
    fn the_secrets_screen_shows_no_more_of_the_reference_than_python() {
        let mut screen = open(ContainerView::Secrets, &full_container());
        let text = render(&mut screen, 80, 24);
        assert!(!text.contains("123456789012"));
        assert!(!text.contains("arn:"));
        assert!(!text.contains("us-east-1"));
    }

    #[test]
    fn renders_environment_at_80x24() {
        let mut screen = open(ContainerView::Environment, &full_container());
        insta::assert_snapshot!(render(&mut screen, 80, 24));
    }

    #[test]
    fn renders_secrets_at_80x24() {
        let mut screen = open(ContainerView::Secrets, &full_container());
        insta::assert_snapshot!(render(&mut screen, 80, 24));
    }

    #[test]
    fn renders_ports_at_80x24() {
        let mut screen = open(ContainerView::Ports, &full_container());
        insta::assert_snapshot!(render(&mut screen, 80, 24));
    }

    #[test]
    fn renders_volumes_at_80x24() {
        let mut screen = open(ContainerView::Volumes, &full_container());
        insta::assert_snapshot!(render(&mut screen, 80, 24));
    }

    #[test]
    fn renders_environment_at_20x5() {
        let mut screen = open(ContainerView::Environment, &full_container());
        insta::assert_snapshot!(render(&mut screen, 20, 5));
    }

    #[test]
    fn renders_empty_at_80x24() {
        let mut screen = open(ContainerView::Secrets, &empty_container());
        insta::assert_snapshot!(render(&mut screen, 80, 24));
    }
}
