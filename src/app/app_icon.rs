//! One local choice for the app's artwork, independent of program and tab icons.
use super::{
    APP_ICON,
    settings_kit::{INSET, card, footnote, section},
    settings_nav,
    theme::*,
    workspace::Workspace,
};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use rex_rune::settings::interface::AppIcon;
use rune::{
    Cursor, El, Icon, Tx, col, el, icon,
    image::{SvgRasterOptions, svg_rgba_with_options},
    row, text,
};

#[rustfmt::skip]
pub(super) static ALTERNATES: [(AppIcon, Icon); 5] = [
    (AppIcon::Bright, Icon::svg("Bright", include_str!("../../resources/icons/rex-bright.svg"))),
    (AppIcon::Twilight, Icon::svg("Twilight", include_str!("../../resources/icons/rex-twilight.svg"))),
    (AppIcon::Vibe, Icon::svg("Vibe", include_str!("../../resources/icons/rex-vibe.svg"))),
    (AppIcon::Shell, Icon::svg("Shell", include_str!("../../resources/icons/rex-shell.svg"))),
    (AppIcon::Spookie, Icon::svg("Spookie", include_str!("../../resources/icons/rex-spookie.svg"))),
];

pub(super) fn svg(choice: AppIcon) -> Option<&'static Icon> {
    ALTERNATES
        .iter()
        .find(|(id, _)| *id == choice)
        .map(|(_, icon)| icon)
}

/// Rune's window API takes an encoded bitmap. Only rasterize the selected alternate.
fn window_png(art: &Icon) -> anyhow::Result<Vec<u8>> {
    let (w, h, rgba) = svg_rgba_with_options(art.body.as_bytes(), &SvgRasterOptions::new(256))?;
    let mut png = Vec::new();
    PngEncoder::new(&mut png).write_image(&rgba, w, h, ExtendedColorType::Rgba8)?;
    Ok(png)
}

pub fn set_window_icon(choice: AppIcon) -> anyhow::Result<()> {
    let bytes = match svg(choice) {
        Some(art) => window_png(art)?,
        None => APP_ICON.to_vec(),
    };
    rune::set_app_icon(bytes).map_err(anyhow::Error::msg)
}

pub fn picture(s: &Workspace, choice: AppIcon, size: f32) -> El {
    if let Some(art) = svg(choice) {
        return icon(art, size);
    }
    // Reserve the same space while the image worker decodes the original PNG.
    let element = el().size(size, size);
    match &s.logo {
        Some(image) => element.pixels(image.pixels()),
        None => element,
    }
}

fn choose(s: &mut Workspace, choice: AppIcon) {
    let previous = s.settings.interface.app_icon;
    if previous != choice {
        s.settings.interface.app_icon = choice;
        if !s.save() {
            s.settings.interface.app_icon = previous;
            return;
        }
        if let Err(error) = set_window_icon(choice) {
            s.notify(format!("Could not load the window icon: {error}"));
        }
    }
    // Selecting the same tile can restore a launcher replaced by an installer.
    if let Err(error) = super::platform::update_launcher(s) {
        s.notify(format!("Could not update the launcher icon: {error}"));
    }
}

pub fn picker(s: &Workspace, room: f32) -> El {
    const TITLE: &str = "App icon";
    let palette = palette();
    let k = palette.kit();
    // Place the two halves side by side where each tile has at least 72 points.
    let count = ALTERNATES.len() + 1;
    let layout = if room >= count as f32 * 72. {
        row()
    } else {
        col()
    };
    let mut group = layout
        .key("app-icons")
        .role("radiogroup")
        .label(TITLE)
        .focus_group()
        .w_full()
        .gap(6.)
        .padding(INSET);
    let half = || row().grow(1.).gap(6.);
    let mut line = half();
    let mut labels = String::new();
    let choices = std::iter::once((AppIcon::Default, "Default"))
        .chain(ALTERNATES.iter().map(|(id, art)| (*id, art.name)));
    for (i, (choice, name)) in choices.enumerate() {
        if i == count / 2 {
            group = group.child(line);
            line = half();
        }
        labels.push_str(name);
        labels.push(' ');
        let on = choice == s.settings.interface.app_icon;
        let mut tile = col()
            .key(format!("app-icon-{name}"))
            .role("radio")
            .label(name)
            .focusable(true)
            .focus_selected(on)
            .focus_ring(2., 2., k.c.border_focus)
            .w(0.)
            .grow(1.)
            .center()
            .py(9.)
            .gap(6.)
            .radius(10.)
            .continuous_corners()
            .on_press(move |s: &mut Workspace, _: &mut Tx| choose(s, choice))
            .child(picture(s, choice, 44.))
            .child(
                text(name)
                    .font(if on { medium(12.) } else { ui(12.) })
                    .color(rgb(if on { ink() } else { muted_on_card_inset() })),
            );
        if on {
            let (fill, outline) = selection(false);
            tile = tile.fill(fill).border(2., outline);
        } else {
            tile = tile
                .cursor(Cursor::Pointer)
                .hover(k.c.hover)
                .press(k.c.pressed);
        }
        line = line.child(tile);
    }
    let group = settings_nav::row(TITLE, labels.trim_end(), group.child(line));
    section(
        TITLE,
        [
            card([group]),
            footnote("New windows use the selected icon. Your desktop may keep its own icon."),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_alternates_render_with_transparent_corners() {
        for (_, icon) in &ALTERNATES {
            let png = window_png(icon).unwrap();
            let pixels = image::load_from_memory(&png).unwrap().into_rgba8();
            assert_eq!(pixels.dimensions(), (256, 256));
            assert_eq!(pixels.get_pixel(0, 0)[3], 0, "{}", icon.name);
            assert_eq!(pixels.get_pixel(128, 128)[3], 255, "{}", icon.name);
        }
    }
}
