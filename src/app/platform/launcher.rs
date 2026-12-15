//! Update only the icon of an existing per-user Rex Rune desktop entry.
use crate::app::{APP_ID, app_icon, workspace::Workspace};
use anyhow::{Result, ensure};
use rex_rune::{platform::dirs, settings::Settings};
use rune::Icon;
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

pub fn update_launcher(s: &Workspace) -> Result<()> {
    if s.options.app_id.is_some()
        || s.options.config.is_some()
        || std::env::var_os("REX_CONFIG_DIR").is_some()
        || s.settings_path != Settings::path()
    {
        return Ok(());
    }
    update(
        &dirs::xdg_data_dir(),
        app_icon::svg(s.settings.interface.app_icon),
    )
}

fn name(icon: &Icon) -> String {
    format!("{APP_ID}-{}", icon.name.to_ascii_lowercase())
}

fn update(data: &Path, art: &Icon) -> Result<()> {
    let applications = data.join("applications");
    let path = applications.join(format!("{APP_ID}.desktop"));
    if !data.is_absolute() || !path.try_exists()? || !path.symlink_metadata()?.is_file() {
        return Ok(());
    }
    let entry = fs::read_to_string(&path)?;
    // Leave custom icons and the icons of any desktop actions alone.
    let Some(current) = entry.strip_prefix("[Desktop Entry]\n").and_then(|main| {
        main.lines()
            .take_while(|line| !line.starts_with('['))
            .find_map(|line| line.strip_prefix("Icon="))
    }) else {
        return Ok(());
    };
    if current != APP_ID && !app_icon::ICONS.iter().any(|(_, art)| current == name(art)) {
        return Ok(());
    }
    let next = name(art);
    let theme = data.join("icons/hicolor");
    let icons = theme.join("scalable/apps");
    fs::create_dir_all(&icons)?;
    let svg = icons.join(format!("{next}.svg"));
    if svg.try_exists()? {
        ensure!(
            svg.symlink_metadata()?.is_file() && fs::read_to_string(&svg)? == art.body,
            "another file already uses {}",
            svg.display()
        );
    } else {
        let mut file = NamedTempFile::new_in(&icons)?;
        file.write_all(art.body.as_bytes())?;
        file.persist_noclobber(svg)?;
    }
    // Desktop icon loaders check the theme root's timestamp for stale caches.
    fs::File::open(theme)?.set_modified(std::time::SystemTime::now())?;
    if current != next {
        let updated = entry.replacen(&format!("\nIcon={current}"), &format!("\nIcon={next}"), 1);
        let mut file = NamedTempFile::new_in(&applications)?;
        file.write_all(updated.as_bytes())?;
        file.as_file()
            .set_permissions(path.metadata()?.permissions())?;
        file.persist(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_rune::settings::interface::AppIcon;
    const ENTRY: &str = include_str!("../../../resources/dev.shuv.rex-rune.desktop");

    #[test]
    fn app_icon_switches_only_the_main_launcher_icon() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let applications = data.join("applications");
        let desktop = applications.join(format!("{APP_ID}.desktop"));
        let shell = app_icon::svg(AppIcon::Shell);
        update(data, shell)?;
        assert!(!applications.exists());
        fs::create_dir(&applications)?;
        let original = format!("{ENTRY}\n[Desktop Action New]\nIcon={APP_ID}\n");
        fs::write(&desktop, &original)?;
        update(data, shell)?;
        assert_eq!(
            fs::read_to_string(&desktop)?,
            original.replacen(
                &format!("Icon={APP_ID}"),
                &format!("Icon={APP_ID}-shell"),
                1
            )
        );
        let svg = data.join(format!("icons/hicolor/scalable/apps/{APP_ID}-shell.svg"));
        assert_eq!(fs::read_to_string(&svg)?, shell.body);
        let theme = data.join("icons/hicolor");
        fs::File::open(&theme)?.set_modified(std::time::UNIX_EPOCH)?;
        update(data, app_icon::svg(AppIcon::Bright))?;
        assert!(theme.metadata()?.modified()? > std::time::UNIX_EPOCH);
        update(data, shell)?;
        let restored = fs::read_to_string(&desktop)?;
        assert!(restored.contains(&format!("Icon={APP_ID}-shell\n")));
        fs::write(&svg, "other artwork")?;
        assert!(update(data, shell).is_err());
        assert_eq!(fs::read_to_string(&svg)?, "other artwork");
        assert_eq!(fs::read_to_string(&desktop)?, restored);
        Ok(())
    }

    #[test]
    fn app_icon_leaves_custom_and_linked_launchers_alone() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let apps = data.join("applications");
        fs::create_dir(&apps)?;
        let path = apps.join(format!("{APP_ID}.desktop"));
        let shell = app_icon::svg(AppIcon::Shell);
        let custom = ENTRY.replace(&format!("Icon={APP_ID}"), "Icon=custom");
        fs::write(&path, &custom)?;
        update(data, shell)?;
        assert_eq!(fs::read_to_string(&path)?, custom);
        let target = data.join("managed.desktop");
        fs::rename(&path, &target)?;
        fs::write(&target, ENTRY)?;
        std::os::unix::fs::symlink(&target, &path)?;
        update(data, shell)?;
        assert!(path.is_symlink());
        assert_eq!(fs::read_to_string(&target)?, ENTRY);
        assert!(!data.join("icons").exists());
        Ok(())
    }
}
