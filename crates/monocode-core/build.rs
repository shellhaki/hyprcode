use std::{env, fs, path::Path};

fn collect(root: &Path, dir: &Path, files: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect(root, &path, files)?;
        } else if entry.file_type()?.is_file()
            && (matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("md" | "json" | "py" | "sh" | "ts" | "tsx" | "mjs")
            ) || matches!(entry.file_name().to_str(), Some("LICENSE" | "gitignore")))
        {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            files.push(format!("({name:?},include_str!({path:?})),"));
        }
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    let vendor = Path::new("../../vendor/hstack").canonicalize()?;
    println!("cargo:rerun-if-changed={}", vendor.display());
    let root = vendor.join("skills");
    let mut files = vec![format!(
        "(\"LICENSE\",include_str!({:?})),",
        vendor.join("LICENSE")
    )];
    collect(&root, &root, &mut files)?;
    files.sort();
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("hstack.rs"),
        format!("&[{}]", files.join("\n")),
    )
}
