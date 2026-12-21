use super::*;

pub(super) fn foreground(custom: &[CustomGame]) -> Option<Found> {
    identify(crate::desktop::foreground()?, custom)
}

fn identify(path: PathBuf, custom: &[CustomGame]) -> Option<Found> {
    let exe = path.file_name()?.to_str()?.to_lowercase();
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    let name = if let Some(game) = custom.iter().find(|g| g.file_name() == exe) {
        game.name.clone()
    } else if IGNORE_EXE.contains(&exe.as_str())
        || NOT_GAMES.contains(&stem.as_str())
        || matches!(
            stem.as_str(),
            "mimiclip" | "searchhost" | "shellexperiencehost" | "applicationframehost" | "startmenuexperiencehost" | "taskmgr"
        )
    {
        return None;
    } else if let Some(dir) =
        path.ancestors().skip(1).find(|p| p.parent().and_then(|a| a.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("common")))
    {
        dir.file_name()?.to_string_lossy().into_owned()
    } else {
        prettify(path.file_stem()?.to_str()?)
    };
    found(name, Some(IconSrc::Exe(path)))
}

#[test]
fn detects_steam_and_custom_titles() {
    let p = PathBuf::from(r"C:\steamapps\common\My Game\bin\game.exe");
    assert_eq!(identify(p.clone(), &[]).unwrap().name, "My Game");
    let custom = [CustomGame { name: "My title".into(), path: p.clone() }];
    assert_eq!(identify(p, &custom).unwrap().name, "My title");
    assert!(identify("discord.exe".into(), &[]).is_none());
    assert_eq!(sanitize("con.mp4"), "_con.mp4");
    assert_eq!(sanitize("Level:1?*."), "Level 1");
}
