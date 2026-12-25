/// Single source of truth for every managed deployment family.
///
/// Adding a new deployment mode requires adding a variant here, which forces
/// exhaustive compile-time updates in snapshot loading, proxy ownership, and
/// mutual-exclusion checks so no mode can be silently missed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeploymentFamily {
    Framegen,
    SmoothMotion,
    Dlss5,
    Anr,
    Frayxel,
    Reframework,
}

impl DeploymentFamily {
    /// All managed deployment families in canonical order.
    pub const ALL: [Self; 6] = [
        Self::Framegen,
        Self::SmoothMotion,
        Self::Dlss5,
        Self::Anr,
        Self::Frayxel,
        Self::Reframework,
    ];

    /// Frame-generation families that are mutually exclusive with one another
    /// inside the same game directory. DLSS5 and REFramework may coexist with
    /// them on distinct proxy slots.
    pub const EXCLUSIVE_FRAMEGEN_GROUP: [Self; 4] =
        [Self::Framegen, Self::SmoothMotion, Self::Anr, Self::Frayxel];

    /// Canonical backup-store and manifest `familyId`.
    pub const fn family_id(self) -> &'static str {
        match self {
            Self::Framegen => "framegen.sm86",
            Self::SmoothMotion => "smooth-motion",
            Self::Dlss5 => "dlss5",
            Self::Anr => "anr",
            Self::Frayxel => "frayxel",
            Self::Reframework => "reframework",
        }
    }

    /// Stable owner key used in `proxyStatus` and conflict error context.
    pub const fn owner_key(self) -> &'static str {
        match self {
            Self::Framegen => "framegen",
            Self::SmoothMotion => "smoothMotion",
            Self::Dlss5 => "dlss5",
            Self::Anr => "anr",
            Self::Frayxel => "frayxel",
            Self::Reframework => "reframework",
        }
    }

    /// Parses a family identifier (including legacy C# `framegen`).
    pub fn from_family_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "framegen" | "framegen.sm86" => Some(Self::Framegen),
            "smooth-motion" => Some(Self::SmoothMotion),
            "dlss5" => Some(Self::Dlss5),
            "anr" => Some(Self::Anr),
            "frayxel" => Some(Self::Frayxel),
            "reframework" => Some(Self::Reframework),
            _ => None,
        }
    }

    /// Returns every family that cannot coexist with `self` in the same game
    /// directory.
    pub fn conflicting_families(self) -> Vec<Self> {
        if !Self::EXCLUSIVE_FRAMEGEN_GROUP.contains(&self) {
            return Vec::new();
        }
        Self::EXCLUSIVE_FRAMEGEN_GROUP
            .into_iter()
            .filter(|other| *other != self)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_framegen_group_is_symmetric() {
        for family in DeploymentFamily::EXCLUSIVE_FRAMEGEN_GROUP {
            let conflicts = family.conflicting_families();
            assert_eq!(
                conflicts.len(),
                DeploymentFamily::EXCLUSIVE_FRAMEGEN_GROUP.len() - 1
            );
            assert!(!conflicts.contains(&family));
            for other in conflicts {
                assert!(other.conflicting_families().contains(&family));
            }
        }
        assert!(DeploymentFamily::Dlss5.conflicting_families().is_empty());
        assert!(
            DeploymentFamily::Reframework
                .conflicting_families()
                .is_empty()
        );
    }

    #[test]
    fn family_ids_round_trip_and_stay_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for family in DeploymentFamily::ALL {
            assert!(seen.insert(family.family_id()));
            assert_eq!(
                DeploymentFamily::from_family_id(family.family_id()),
                Some(family)
            );
        }
        assert_eq!(
            DeploymentFamily::from_family_id("framegen"),
            Some(DeploymentFamily::Framegen)
        );
    }
}
