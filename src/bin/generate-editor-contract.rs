use auralia::editor_contract;
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::write(
        root.join("editor/ui/src/lib/api.generated.ts"),
        editor_contract::typescript(),
    )?;
    let schema_directory = root.join("docs/generated");
    fs::create_dir_all(&schema_directory)?;
    fs::write(
        schema_directory.join("editor-api.schema.json"),
        serde_json::to_string_pretty(&editor_contract::json_schema())? + "\n",
    )?;
    Ok(())
}
