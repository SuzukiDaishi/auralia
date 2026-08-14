use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! revision_type {
    ($name:ident) => {
        #[derive(
            Debug,
            Clone,
            Copy,
            Default,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Serialize,
            Deserialize,
            JsonSchema,
            TS,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);
    };
}

revision_type!(AuthoringRevision);
revision_type!(AssetCatalogRevision);
revision_type!(BuildInputRevision);
revision_type!(PreviewGeneration);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct RevisionVector {
    #[ts(type = "number")]
    pub authoring: AuthoringRevision,
    #[ts(type = "number")]
    pub asset_catalog: AssetCatalogRevision,
    #[ts(type = "number")]
    pub build_input: BuildInputRevision,
    #[ts(type = "number")]
    pub preview_generation: PreviewGeneration,
}
