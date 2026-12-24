#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    TwoD,
    ThreeD,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::TwoD => "2D",
            Self::ThreeD => "3D",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Layers,
    Components,
    Nets,
    Issues,
    Analysis,
}

impl LeftTab {
    pub const ALL: [Self; 5] = [
        Self::Layers,
        Self::Components,
        Self::Nets,
        Self::Issues,
        Self::Analysis,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Layers => "Layers",
            Self::Components => "Parts",
            Self::Nets => "Nets",
            Self::Issues => "Issues",
            Self::Analysis => "Analyze",
        }
    }
}
