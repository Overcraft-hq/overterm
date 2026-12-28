//! What a status dot says besides its colour (`StatusDotKind`), and whether
//! the dots take shapes (`StatusShapes`): macOS's Differentiate Without
//! Colour, or `accessibility.statusShapes` set to `always`.

/// The four shapes Differentiate Without Colour turns a dot into — a check
/// for good, a cross for failed, a ring for on its way, filled for at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusDotKind {
    /// Running, open, connected, healthy.
    Good,
    /// Failed, unhealthy, down.
    Failed,
    /// On its way: connecting, starting, paused, waiting.
    Pending,
    /// At rest, or nothing to say: stopped, closed, idle.
    Idle,
}

/// How a dot is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// A filled circle.
    Dot,
    /// A circle's outline.
    Ring,
    /// An SF Symbol, filled with the colour.
    Symbol(&'static str),
}

impl StatusDotKind {
    pub const ALL: [StatusDotKind; 4] =
        [StatusDotKind::Good, StatusDotKind::Failed, StatusDotKind::Pending, StatusDotKind::Idle];

    pub fn raw(self) -> &'static str {
        match self {
            StatusDotKind::Good => "good",
            StatusDotKind::Failed => "failed",
            StatusDotKind::Pending => "pending",
            StatusDotKind::Idle => "idle",
        }
    }

    pub fn from_raw(raw: &str) -> Option<StatusDotKind> {
        StatusDotKind::ALL.into_iter().find(|it| it.raw() == raw)
    }

    /// The plain dot unless colour mustn't carry it alone.
    pub fn shape(self, differentiate: bool) -> Shape {
        if !differentiate {
            return Shape::Dot;
        }
        match self {
            StatusDotKind::Good => Shape::Symbol("checkmark.circle.fill"),
            StatusDotKind::Failed => Shape::Symbol("xmark.circle.fill"),
            StatusDotKind::Pending => Shape::Ring,
            StatusDotKind::Idle => Shape::Dot,
        }
    }

    /// The kind's word, for a dot whose caller has none of its own — what
    /// VoiceOver says.
    pub fn word(self) -> &'static str {
        match self {
            StatusDotKind::Good => "OK",
            StatusDotKind::Failed => "Failed",
            StatusDotKind::Pending => "In progress",
            StatusDotKind::Idle => "Idle",
        }
    }
}

/// Whether the dots take shapes: an override (a test's, a scenario's) wins;
/// without one, `always` (`accessibility.statusShapes`), else the system.
pub fn differentiate(override_: Option<bool>, always: bool, system: bool) -> bool {
    override_.unwrap_or(always || system)
}
