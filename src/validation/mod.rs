pub(crate) mod analyze;
pub(crate) mod overlap;

use crate::placement::types::InstanceId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub(crate) enum IssueKind {
    Overlap,
    WithoutPrerequisite,
    ExceedsMax,
    UnknownBuilding,
}

impl IssueKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Overlap => "Overlap",
            Self::WithoutPrerequisite => "Without prerequisite",
            Self::ExceedsMax => "Exceeds max allowed",
            Self::UnknownBuilding => "Unknown building",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub(crate) struct Issue {
    pub(crate) kind: IssueKind,
    pub(crate) instance_id: InstanceId,
    pub(crate) detail: String,
}
