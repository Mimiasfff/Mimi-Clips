use crate::config::data_dir;
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;
use std::path::{Path, PathBuf};

fn file(name: &str) -> PathBuf {
    data_dir().join(format!("{name}.json"))
}

pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read(file(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(name: &str, what: &impl Serialize) {
    if let Ok(text) = serde_json::to_vec(what) {
        let _ = put(&file(name), &text);
    }
}

pub fn put(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let _ = std::fs::remove_file(&part);
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let written = open.open(&part).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()));
    written.and_then(|()| std::fs::rename(&part, to)).inspect_err(|_| _ = std::fs::remove_file(&part))
}

pub fn forget(name: &str) {
    let _ = std::fs::remove_file(file(name));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_replaced_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("mimiclip-keep-{}", std::process::id()));
        let to = dir.join("deep").join("library.json");
        put(&to, b"first").unwrap();
        std::fs::write(dir.join("deep").join("library.json.part"), "left behind by a crash").unwrap();
        put(&to, b"second").unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"second");
        assert!(put(&dir.join("deep"), b"no").is_err(), "a folder is in the way");
        let names: Vec<_> = std::fs::read_dir(dir.join("deep")).unwrap().flatten().map(|f| f.file_name()).collect();
        assert_eq!((names, dir.join("deep.part").exists()), (vec!["library.json".into()], false));
        let _ = std::fs::remove_dir_all(dir);
    }
}
