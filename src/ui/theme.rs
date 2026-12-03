use lazy_ecs_core::service::ServiceHealth;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Healthy,
    Warning,
    Pending,
    Failure,
}

impl Tone {
    pub(crate) const fn symbol(self) -> &'static str {
        match self {
            Self::Healthy => "✓",
            Self::Warning => "▲",
            Self::Pending => "●",
            Self::Failure => "✗",
        }
    }

    pub(crate) const fn style(self) -> Style {
        match self {
            Self::Healthy => Style::new().fg(Color::Green),
            Self::Warning | Self::Pending => Style::new().fg(Color::Yellow),
            Self::Failure => Style::new().fg(Color::Red),
        }
    }

    pub(crate) fn span(self) -> Span<'static> {
        Span::styled(self.symbol(), self.style())
    }
}

pub(crate) const fn health_tone(health: ServiceHealth) -> Tone {
    match health {
        ServiceHealth::Healthy => Tone::Healthy,
        ServiceHealth::Scaling => Tone::Warning,
        ServiceHealth::Pending => Tone::Pending,
        ServiceHealth::OverScaled => Tone::Failure,
    }
}

pub(crate) const SELECTED: Style = Style::new()
    .bg(Color::DarkGray)
    .add_modifier(Modifier::BOLD);
pub(crate) const DIM: Style = Style::new().add_modifier(Modifier::DIM);
pub(crate) const HEADER: Style = Style::new().add_modifier(Modifier::BOLD);
pub(crate) const ERROR: Style = Tone::Failure.style();
pub(crate) const STATUS: Style = Tone::Warning.style();
pub(crate) const KEY_HINT: Style = Style::new().fg(Color::Cyan);
pub(crate) const INFO: Style = Style::new().fg(Color::Blue);
pub(crate) const CURSOR: Style = Style::new().add_modifier(Modifier::REVERSED);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_is_one_cell_wide() {
        for tone in [Tone::Healthy, Tone::Warning, Tone::Pending, Tone::Failure] {
            assert_eq!(tone.span().width(), 1, "{tone:?}");
        }
    }

    #[test]
    fn service_health_maps_to_a_tone() {
        let cases = [
            (ServiceHealth::Healthy, Tone::Healthy),
            (ServiceHealth::Scaling, Tone::Warning),
            (ServiceHealth::Pending, Tone::Pending),
            (ServiceHealth::OverScaled, Tone::Failure),
        ];
        for (health, tone) in cases {
            assert_eq!(health_tone(health), tone, "{health:?}");
        }
    }

    #[test]
    fn tones_differ_in_symbol() {
        let tones = [Tone::Healthy, Tone::Warning, Tone::Pending, Tone::Failure];
        for (index, a) in tones.iter().enumerate() {
            for b in tones.iter().skip(index.saturating_add(1)) {
                assert_ne!(a.symbol(), b.symbol());
            }
        }
    }
}
