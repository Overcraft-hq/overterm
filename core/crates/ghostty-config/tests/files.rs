//! Files in a temporary folder, read as Ghostty reads them.

use ghostty_config::{
    Action, Adjustment, Appearance, Binding, CellColor, ClipboardAccess, Command, CopyOnSelect,
    CursorStyle, Keybinds, Loaded, OptionAsAlt, PictureFit, Places, Reader, Reason, Rgb,
    ScrollMultiplier, ShellIntegration, Theme,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        Self(TempDir::new().unwrap())
    }

    /// With this in the file Ghostty writes for a new person.
    fn with(config: &str) -> Self {
        let home = Self::new();
        home.write(".config/ghostty/config.ghostty", config);
        home
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn reader(&self) -> Reader {
        let own = Keybinds::of(&["cmd+c=copy_to_clipboard", "cmd+v=paste_from_clipboard"]);
        let later = |action: &Action| matches!(action, Action::NewTab | Action::NewSplit(_));
        let performs = move |binding: &Binding| !binding.actions.iter().any(later);
        Reader::new(Places::new(self.path(), None), own, performs)
    }

    fn read(&self) -> Loaded {
        self.reader().read(Appearance::Dark)
    }
}

/// Each line that has no effect: its number, key and reason.
fn refused(loaded: &Loaded) -> Vec<(usize, &str, String)> {
    let one = loaded.not_applied.iter();
    one.map(|one| (one.line.unwrap_or(0), one.key.as_str(), one.reason.to_string())).collect()
}

#[track_caller]
fn applied(loaded: &Loaded) {
    assert_eq!(refused(loaded), []);
}

#[test]
fn no_file_sets_nothing_and_makes_none() {
    let home = Home::new();
    let loaded = home.read();
    applied(&loaded);
    assert!(loaded.files.is_empty());
    assert_eq!(loaded.config.font_size, None);
    assert_eq!(loaded.config.keybinds.iter().count(), 2);
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn every_applied_key_is_read() {
    let home = Home::with(
        r##"
        font-family = Iosevka
        font-family = "Noto Sans Mono CJK JP"
        font-family-bold = Iosevka Heavy
        font-family-italic = Iosevka Slab
        font-family-bold-italic = Iosevka Term
        font-feature = -calt, ss01
        font-feature = "cv02" = 3
        font-size = 14.5
        adjust-cell-height = 20%
        foreground = #c0caf5
        background = 1a1b26
        palette = 0=#15161e
        palette = 0x1 = red
        palette = 255=#ffffff
        selection-foreground = white
        selection-background = #283457
        search-foreground = cell-background
        search-background = #ffff00
        search-selected-foreground = black
        search-selected-background = cell-foreground
        cursor-color = cell-foreground
        cursor-text = #1a1b26
        cursor-style = block_hollow
        cursor-style-blink = false
        minimum-contrast = 1.1
        background-image = ../sea.png
        background-image-opacity = 0.4
        background-image-fit = cover
        window-padding-x = 2, 4
        window-padding-y = 6
        scrollback-limit = 10_000_000
        scrollback-limit-lines = unlimited
        macos-option-as-alt = left
        copy-on-select = clipboard
        clipboard-read = deny
        clipboard-write = ask
        clipboard-paste-protection = false
        clipboard-paste-bracketed-safe = f
        mouse-hide-while-typing
        link-url = false
        cursor-click-to-move = false
        image-storage-limit = 4_294_967_295
        font-thicken
        adjust-cursor-thickness = 3
        macos-auto-secure-input = false
        mouse-scroll-multiplier = precision:0.5
        "##,
    );
    let loaded = home.read();
    applied(&loaded);
    let config = &loaded.config;
    assert_eq!(config.font_family, ["Iosevka", "Noto Sans Mono CJK JP"]);
    assert_eq!(config.font_family_bold, ["Iosevka Heavy"]);
    assert_eq!(config.font_family_italic, ["Iosevka Slab"]);
    assert_eq!(config.font_family_bold_italic, ["Iosevka Term"]);
    let features: Vec<_> = config.font_features.iter().map(|f| (f.tag.as_str(), f.value)).collect();
    assert_eq!(features, [("calt", 0), ("ss01", 1), ("cv02", 3)]);
    assert_eq!(config.background_image, Some(home.path().join(".config/ghostty/../sea.png")));
    assert_eq!(config.background_image_opacity, Some(0.4));
    assert_eq!(config.background_image_fit, Some(PictureFit::Cover));
    assert_eq!(config.font_size, Some(14.5));
    assert_eq!(config.cell_height, Some(Adjustment::Part(0.2)));
    assert_eq!(config.foreground, Some(Rgb::new(0xc0, 0xca, 0xf5)));
    assert_eq!(config.background, Some(Rgb::new(0x1a, 0x1b, 0x26)));
    assert_eq!(config.palette.len(), 3);
    assert_eq!(config.palette[&1], Rgb::new(255, 0, 0));
    assert_eq!(config.selection_foreground, Some(Rgb::new(255, 255, 255)));
    assert_eq!(config.selection_background, Some(Rgb::new(0x28, 0x34, 0x57)));
    assert_eq!(config.search_foreground, Some(CellColor::Background));
    assert_eq!(config.search_background, Some(CellColor::Color(Rgb::new(255, 255, 0))));
    assert_eq!(config.search_selected_foreground, Some(CellColor::Color(Rgb::new(0, 0, 0))));
    assert_eq!(config.search_selected_background, Some(CellColor::Foreground));
    assert_eq!((config.link_url, config.auto_secure_input), (Some(false), Some(false)));
    assert_eq!((config.click_to_move, config.image_bytes), (Some(false), Some(u32::MAX)));
    assert_eq!(config.font_thicken, Some(true));
    assert_eq!(config.cursor_thickness, Some(Adjustment::Pixels(3)));
    assert_eq!(config.cursor_color, Some(CellColor::Foreground));
    assert_eq!(config.cursor_text, Some(CellColor::Color(Rgb::new(0x1a, 0x1b, 0x26))));
    assert_eq!(config.cursor_style, Some(CursorStyle::HollowBlock));
    assert_eq!(config.cursor_blinks, Some(false));
    assert_eq!(config.minimum_contrast, Some(1.1));
    assert_eq!(config.padding_x, Some((2, 4)));
    assert_eq!(config.padding_y, Some((6, 6)));
    assert_eq!(config.scrollback_bytes, Some(10_000_000));
    assert_eq!(config.scrollback_lines, Some(u64::MAX));
    assert_eq!(config.option_as_alt, Some(OptionAsAlt::Left));
    assert_eq!(config.copy_on_select, Some(CopyOnSelect::Clipboard));
    assert_eq!(config.clipboard_read, Some(ClipboardAccess::Deny));
    assert_eq!(config.clipboard_write, Some(ClipboardAccess::Ask));
    assert_eq!(config.paste_protection, Some(false));
    assert_eq!(config.paste_bracketed_safe, Some(false));
    assert_eq!(config.hide_mouse_while_typing, Some(true));
    let multiplier = ScrollMultiplier { precision: 0.5, discrete: 3.0 };
    assert_eq!(config.scroll_multiplier, Some(multiplier));
}

#[test]
fn a_wrong_line_is_told_of_and_stops_nothing() {
    let home = Home::with(
        "font-size = big\n\
         # font-size = 1\n\
         fontsize = 12\n\
         window-decoration = none\n\
         window-decoration =\n\
         env = RUN=touch 'ran'\n\
         palette = 256=#fff\n\
         background = #12\n\
         font-family\n\
         background-opacity\n\
         font-feature = liga, toolongtag, -kern\n\
         selection-background = cell-foreground\n\
         window-padding-x = 1,2,3\n\
         font-size = 16 # not a comment\n\
         font-size = 15\n",
    );
    let loaded = home.read();
    let unsupported = "Overterm doesn't have this setting";
    let expected = [
        (1, "font-size", "not a number"),
        (3, "fontsize", "Ghostty has no such setting"),
        (4, "window-decoration", unsupported),
        (6, "env", unsupported),
        (7, "palette", "the palette's colours are 0 to 255"),
        (8, "background", "not a colour"),
        (9, "font-family", "it needs a value"),
        (10, "background-opacity", unsupported),
        (11, "font-feature", "toolongtag is no font feature"),
        (12, "selection-background", "a selection in the cells' own colours is not supported"),
        (13, "window-padding-x", "neither a whole number nor two with a comma"),
        (14, "font-size", "not a number"),
    ];
    let expected: Vec<_> =
        expected.into_iter().map(|(line, key, why)| (line, key, why.to_owned())).collect();
    assert_eq!(refused(&loaded), expected);
    assert_eq!(loaded.config.font_size, Some(15.0));
    assert_eq!(loaded.config.font_features.len(), 2);
    let refused = &loaded.not_applied[3];
    assert_eq!(refused.value, "RUN=touch 'ran'");
    assert!(matches!(refused.reason, Reason::NotSupported(_)));
    assert!(refused.file.ends_with("config.ghostty"));
}

#[test]
fn a_command_is_a_line_unless_it_says_how_it_is_started() {
    let of = |lines: &str| {
        let loaded = Home::with(lines).read();
        let why: Vec<_> = refused(&loaded).into_iter().map(|(_, _, why)| why).collect();
        (loaded.config.command, loaded.config.initial_command, why)
    };
    let line = |text: &str| Some(Command::Line(text.into()));
    let direct =
        |words: &[&str]| Some(Command::Direct(words.iter().map(|&word| word.to_owned()).collect()));
    for (text, expected) in [
        ("fish", line("fish")),
        ("  nvim -c 'set ft=c' ", line("nvim -c 'set ft=c'")),
        (r#""C:\Program Files\a.exe" -l"#, line(r#""C:\Program Files\a.exe" -l"#)),
        (r#""nvim a""#, line("nvim a")),
        ("shell: zsh", Some(Command::Shell("zsh".into()))),
        ("direct:nvim  'a b'", direct(&["nvim", "'a", "b'"])),
        ("other:thing", line("other:thing")),
        ("", None),
    ] {
        let said = of(&format!("command = {text}\ninitial-command = {text}\n"));
        assert_eq!(said, (expected.clone(), expected, vec![]), "{text}");
    }
    assert_eq!(of("command = fish\ncommand =\n").0, None);
    // A wrong one leaves what was said before.
    let why = "it names no program".to_owned();
    assert_eq!(of("command = fish\ncommand = direct: \n"), (line("fish"), None, vec![why]));
}

#[test]
fn a_shells_features_are_read_as_ghostty_reads_them() {
    let of = |lines: &str| {
        let home = Home::with(lines);
        let loaded = home.read();
        let whys: Vec<_> = refused(&loaded).into_iter().map(|(_, _, why)| why).collect();
        let features = loaded.config.shell_features;
        (features.map(|f| (f.cursor, f.title)), whys)
    };
    let key = "shell-integration-features";
    assert_eq!(of(&format!("{key} = no-cursor")), (Some((false, true)), vec![]));
    assert_eq!(of(&format!("{key} = no-title, no-sudo,path")), (Some((true, false)), vec![]));
    assert_eq!(of(&format!("{key} = false")), (Some((false, false)), vec![]));
    // The later line begins again from the defaults.
    let twice = format!("{key} = no-cursor\n{key} = no-title");
    assert_eq!(of(&twice), (Some((true, false)), vec![]));
    let lacks = |what: &str| vec![format!("Overterm doesn't have {what} yet")];
    assert_eq!(of(&format!("{key} = no-title,sudo")), (Some((true, false)), lacks("sudo")));
    let all = lacks("sudo, ssh-env, ssh-terminfo");
    assert_eq!(of(&format!("{key} = true")), (Some((true, true)), all));
    let wrong = vec!["prompt is no feature of it".to_owned()];
    assert_eq!(of(&format!("{key} = no-cursor,prompt")), (None, wrong));

    let loaded = Home::with("shell-integration = zsh\nshell-integration = nushell\n").read();
    assert_eq!(loaded.config.shell_integration, Some(ShellIntegration::Zsh));
    assert_eq!(refused(&loaded)[0].2, "Overterm has none for nushell yet");
}

#[test]
fn an_empty_value_goes_back_to_the_default() {
    let home = Home::with(
        "font-family = A\nfont-family = \"\"\nfont-family = B\n\
         font-size = 20\nfont-size =\npalette = 1=#fff\npalette =\n\
         cursor-style-blink = true\ncursor-style-blink =\n\
         copy-on-select = both\ncopy-on-select =\n\
         keybind = cmd+x=reset\nkeybind =\ntheme = Dracula\ntheme =\n",
    );
    let loaded = home.read();
    applied(&loaded);
    assert_eq!(loaded.config.font_family, ["B"]);
    let mut left = loaded.config.clone();
    left.font_family.clear();
    assert_eq!(left, Home::new().read().config);
}

#[test]
fn values_are_kept_within_ghosttys_bounds() {
    let home = Home::with(
        "font-size = 9999\nminimum-contrast = 0\nmouse-scroll-multiplier = 0\n\
         adjust-cell-height = -300%\ncopy-on-select = false\n",
    );
    let loaded = home.read();
    applied(&loaded);
    assert_eq!(loaded.config.font_size, Some(255.0));
    assert_eq!(loaded.config.minimum_contrast, Some(1.0));
    let least = ScrollMultiplier { precision: 0.01, discrete: 0.01 };
    assert_eq!(loaded.config.scroll_multiplier, Some(least));
    assert_eq!(loaded.config.cell_height.unwrap().apply(20.0), 0.0);
    assert_eq!(loaded.config.copy_on_select, Some(CopyOnSelect::None));
}

#[test]
fn a_byte_order_mark_and_windows_line_ends_are_no_matter() {
    let home = Home::with("\u{feff}font-size = 12\r\n\r\nfont-family = \"Menlo\"\r\n");
    let loaded = home.read();
    applied(&loaded);
    assert_eq!(loaded.config.font_size, Some(12.0));
    assert_eq!(loaded.config.font_family, ["Menlo"]);
}

#[test]
fn the_files_are_read_in_ghosttys_order() {
    let home = Home::new();
    home.write(".config/ghostty/config", "font-size = 1\nfont-family = old\n");
    home.write(".config/ghostty/config.ghostty", "font-size = 2\n");
    assert_eq!(home.read().config.font_size, Some(2.0));
    assert_eq!(home.read().config.font_family, ["old"]);
    let support = "Library/Application Support/com.mitchellh.ghostty";
    home.write(&format!("{support}/config"), "font-size = 3\n");
    home.write(&format!("{support}/config.ghostty"), "font-size = 4\n");
    let loaded = home.read();
    let mac = cfg!(target_os = "macos");
    assert_eq!(loaded.config.font_size, Some(if mac { 4.0 } else { 2.0 }));
    assert_eq!(loaded.files.len(), if mac { 4 } else { 2 });

    let elsewhere = Home::new();
    elsewhere.write("ghostty/config", "font-size = 9\n");
    let places = Places::new(home.path(), Some(elsewhere.path()));
    let first = places.files().next().unwrap();
    assert_eq!(first, elsewhere.path().join("ghostty/config"));
    assert_eq!(places.themes.unwrap(), elsewhere.path().join("ghostty/themes"));
    // One that isn't a full path would be another folder each time.
    let places = Places::new(home.path(), Some(Path::new("relative")));
    assert_eq!(places.files().next().unwrap(), home.path().join(".config/ghostty/config"));
}

#[test]
fn a_file_named_comes_after_the_one_that_names_it() {
    let home = Home::with(
        "config-file = parts/one\nfont-size = 1\nconfig-file = ?missing\n\
         config-file = ?\"two words\"\nconfig-file = gone\n",
    );
    home.write(".config/ghostty/parts/one", "config-file = deeper\nfont-size = 2\n");
    home.write(".config/ghostty/two words", "font-size = 3\ncursor-style = bar\n");
    home.write(".config/ghostty/parts/deeper", "font-size = 4\nconfig-file = ~/of-home\n");
    home.write("of-home", "font-family = Home\n");
    let loaded = home.read();
    assert_eq!(refused(&loaded), [(5, "config-file", "there is no such file".to_owned())]);
    // The files named first, in their order, then those they name.
    assert_eq!(loaded.config.font_size, Some(4.0));
    assert_eq!(loaded.config.cursor_style, Some(CursorStyle::Bar));
    assert_eq!(loaded.config.font_family, ["Home"]);
    let names: Vec<_> =
        loaded.files.iter().map(|file| file.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(names, ["config.ghostty", "one", "two words", "deeper", "of-home"]);
}

#[test]
fn files_that_name_each_other_are_read_once() {
    let home = Home::with("config-file = a\n");
    home.write(".config/ghostty/a", "config-file = ../ghostty/b\nfont-size = 5\n");
    home.write(".config/ghostty/b", "config-file = a\nconfig-file = b\nconfig-file = ./b\n");
    let loaded = home.read();
    assert_eq!(loaded.not_applied.len(), 3);
    assert!(loaded.not_applied.iter().all(|one| matches!(one.reason, Reason::File(_))));
    assert_eq!(loaded.files.len(), 3);
    assert_eq!(loaded.config.font_size, Some(5.0));
}

#[test]
fn an_empty_config_file_forgets_those_before_it() {
    let home = Home::with("config-file = a\nconfig-file =\nconfig-file = b\n");
    home.write(".config/ghostty/a", "font-size = 1\n");
    home.write(".config/ghostty/b", "font-family = B\n");
    let loaded = home.read();
    applied(&loaded);
    assert_eq!((loaded.config.font_size, loaded.config.font_family.len()), (None, 1));
}

#[test]
fn sizes_and_numbers_of_files_have_an_end() {
    let home = Home::with("config-file = big\nconfig-file = chain0\nconfig-file = .\n");
    home.write(".config/ghostty/big", vec![b'#'; (1 << 20) + 1]);
    for at in 0..100 {
        let next = format!("config-file = chain{}\n", at + 1);
        home.write(&format!(".config/ghostty/chain{at}"), next);
    }
    let loaded = home.read();
    let reasons: Vec<_> = refused(&loaded).into_iter().map(|(.., why)| why).collect();
    assert_eq!(reasons, ["longer than 1 MB", "not a file", "more than 64 files"]);

    let long = format!("font-family = {}\nfont-size = 7\n", "x".repeat(5000));
    let loaded = Home::with(&long).read();
    assert_eq!(refused(&loaded), [(1, "font-family", "longer than 4094 bytes".to_owned())]);
    assert!(loaded.not_applied[0].value.len() <= 200);
    assert_eq!(loaded.config.font_size, Some(7.0));

    let loaded = Home::with(&"nothing\n".repeat(5000)).read();
    assert_eq!(loaded.not_applied.len(), 1000);
}

#[test]
fn bytes_that_are_no_text_are_their_lines_alone() {
    let home = Home::new();
    home.write(".config/ghostty/config", b"font-family = \xff\xfe\nfont-size = 8\n");
    let loaded = home.read();
    assert_eq!(refused(&loaded), [(1, "font-family", "not UTF-8".to_owned())]);
    assert_eq!(loaded.config.font_size, Some(8.0));
}

#[test]
fn a_theme_goes_under_what_the_person_sets() {
    let home = Home::with("background = #010203\ntheme = Dracula\npalette = 1=#040506\n");
    let loaded = home.read();
    applied(&loaded);
    let config = &loaded.config;
    assert_eq!(config.theme, Some(Theme::One("Dracula".into())));
    assert_eq!(config.background, Some(Rgb::new(1, 2, 3)));
    assert_eq!(config.foreground, Some(Rgb::new(0xf8, 0xf8, 0xf2)));
    assert_eq!(config.palette[&1], Rgb::new(4, 5, 6));
    assert_eq!(config.palette[&2], Rgb::new(0x50, 0xfa, 0x7b));
    assert_eq!(config.palette.len(), 16);
}

#[test]
fn the_persons_theme_is_before_ghosttys_of_that_name() {
    let home = Home::with("theme = Dracula\n");
    home.write(
        ".config/ghostty/themes/Dracula",
        "background = #111111\nfont-size = 11\ntheme = Nord\nconfig-file = x\nnonsense = 1\n",
    );
    let loaded = home.read();
    assert_eq!(loaded.config.background, Some(Rgb::new(0x11, 0x11, 0x11)));
    assert_eq!(loaded.config.foreground, None);
    assert_eq!(loaded.config.font_size, Some(11.0));
    let lines: Vec<_> = refused(&loaded).into_iter().map(|(line, key, _)| (line, key)).collect();
    assert_eq!(lines, [(3, "theme"), (4, "config-file"), (5, "nonsense")]);
    assert!(loaded.files.iter().any(|file| file.ends_with("themes/Dracula")));
}

/// What the app's own settings say is over all of it, a theme under the lines
/// still.
#[test]
fn an_apps_own_lines_have_the_last_word() {
    let home = Home::with("theme = Nord\nfont-size = 11\nbackground = #010203\nfont-family = A\n");
    let mut reader = home.reader();
    let line = |key: &str, value: &str| (key.to_owned(), value.to_owned());
    let settings = std::path::Path::new("settings.json");
    reader.over(
        settings,
        [
            line("theme", "Dracula"),
            line("font-size", "14"),
            line("cursor-style", "square"),
            // No line of its own comes in with a value.
            line("font-family", "B\ncommand = x"),
        ],
    );
    let loaded = reader.read(Appearance::Dark);
    assert_eq!(loaded.config.theme, Some(Theme::One("Dracula".into())));
    assert_eq!(loaded.config.foreground, Some(Rgb::new(0xf8, 0xf8, 0xf2)));
    assert_eq!(loaded.config.background, Some(Rgb::new(1, 2, 3)));
    assert_eq!(loaded.config.font_size, Some(14.0));
    assert_eq!(loaded.config.command, None);
    let [wrong] = &loaded.not_applied[..] else { panic!("{:?}", loaded.not_applied) };
    assert_eq!((&*wrong.file, wrong.line, &*wrong.key), (settings, None, "cursor-style"));
    // Others in their place, and none.
    reader.over(settings, []);
    let (without, changed) = reader.reload(&loaded, Appearance::Dark);
    assert_eq!(without.config.font_size, Some(11.0));
    assert!(changed.contains(&"theme"), "{changed:?}");
}

#[test]
fn a_theme_may_follow_the_systems_appearance() {
    let home = Home::with("theme = light:Day,dark:Night\n");
    home.write(".config/ghostty/themes/Day", "background = #ffffff\n");
    home.write(".config/ghostty/themes/Night", "background = #000000\n");
    let day = home.reader().read(Appearance::Light);
    assert_eq!(day.config.background, Some(Rgb::new(255, 255, 255)));
    let (night, changed) = home.reader().reload(&day, Appearance::Dark);
    assert_eq!(night.config.background, Some(Rgb::new(0, 0, 0)));
    assert_eq!(changed, ["background"]);
}

#[test]
fn a_themes_name_is_no_way_to_other_files() {
    let home = Home::new();
    let secret = home.write(".config/ghostty/secret", "background = #123456\n");
    home.write(".config/ghostty/themes/ok", "");
    for name in ["../secret", "./ok", "..", ".", "themes/ok", "ok/../../secret"] {
        home.write(".config/ghostty/config.ghostty", format!("theme = {name}\n"));
        let loaded = home.read();
        assert_eq!(loaded.not_applied.len(), 1, "{name}");
        assert_eq!(loaded.config.background, None, "{name}");
    }
    // Ghostty takes a full path, which is the person's own word.
    home.write(".config/ghostty/config.ghostty", format!("theme = {}\n", secret.display()));
    assert_eq!(home.read().config.background, Some(Rgb::new(0x12, 0x34, 0x56)));
    home.write(".config/ghostty/config.ghostty", "theme = Not One\nfont-size = 3\n");
    let loaded = home.read();
    let missing = "there is no theme called Not One".to_owned();
    assert_eq!(refused(&loaded), [(1, "theme", missing)]);
    assert_eq!(loaded.config.font_size, Some(3.0));
}

#[test]
fn keybinds_change_the_apps_own() {
    let home = Home::with(
        "keybind = cmd+c=unbind\n\
         keybind = ctrl+a=text:\\x15\n\
         keybind = chain=scroll_to_bottom\n\
         keybind = cmd+t=new_tab\n\
         keybind = chain=reset\n\
         keybind = cmd+v=new_tab\n\
         keybind = global:cmd+g=reset\n\
         keybind = ctrl+b>c=reset\n\
         keybind = ctrl+b=nothing\n",
    );
    let loaded = home.read();
    let lines: Vec<_> = refused(&loaded).into_iter().map(|(line, _, why)| (line, why)).collect();
    let expected = [
        (4, "Overterm can't do new_tab yet"),
        (5, "the keybind it goes on from has no effect"),
        (6, "Overterm can't do new_tab yet"),
        (7, "global: keys are not supported"),
        (8, "key sequences are not supported"),
        (9, "no action is called nothing"),
    ];
    assert_eq!(lines, expected.map(|(line, why)| (line, why.to_owned())));
    let bound: Vec<Vec<&str>> = loaded
        .config
        .keybinds
        .iter()
        .map(|binding| binding.actions.iter().map(Action::name).collect())
        .collect();
    // What can't be done takes no key from what can.
    assert_eq!(bound, [vec!["paste_from_clipboard"], vec!["text", "scroll_to_bottom"]]);

    let home = Home::with("keybind = clear\nkeybind = chain=reset\nkeybind = a=ignore\n");
    let loaded = home.read();
    assert_eq!(refused(&loaded)[0].0, 2);
    assert_eq!(loaded.config.keybinds.iter().count(), 1);
}

#[test]
fn reading_again_says_what_changed() {
    let home = Home::with("font-size = 12\nbackground = #000\n");
    let reader = home.reader();
    let before = reader.read(Appearance::Dark);
    let (same, changed) = reader.reload(&before, Appearance::Dark);
    assert_eq!((&same, changed.len()), (&before, 0));
    home.write(
        ".config/ghostty/config.ghostty",
        "background = #000\ncursor-style = bar\nkeybind = clear\nnope = 1\n",
    );
    let (after, changed) = reader.reload(&before, Appearance::Dark);
    assert_eq!(changed, ["font-size", "cursor-style", "keybind"]);
    assert_eq!(after.not_applied.len(), 1);
}

#[test]
fn a_picture_is_named_as_a_file_is() {
    let home = Home::new();
    let named = |line: &str| {
        home.write(".config/ghostty/config", line);
        home.read().config.background_image
    };
    let sea = home.path().join("sea.png");
    assert_eq!(named("background-image = ~/sea.png"), Some(sea.clone()));
    assert_eq!(named(&format!("background-image = ?\"{}\"", sea.display())), Some(sea.clone()));
    let beside = home.path().join(".config/ghostty").join("sea.png");
    assert_eq!(named("background-image = sea.png"), Some(beside));
    assert_eq!(named("background-image = sea.png\nbackground-image ="), None);

    // An isolated run names none outside of its home.
    let mut places = Places::new(home.path(), None);
    places.within = Some(home.path().to_owned());
    let isolated = Reader::new(places, Keybinds::new(), |_: &Binding| true);
    let outside = Home::new().write("sea.png", "");
    home.write(".config/ghostty/config", format!("background-image = {}", outside.display()));
    assert_eq!(isolated.read(Appearance::Dark).config.background_image, None);
    home.write("sea.png", "");
    home.write(".config/ghostty/config", "background-image = ~/sea.png");
    assert_eq!(isolated.read(Appearance::Dark).config.background_image, Some(sea));
}

/// The hard rule for isolated runs: whatever is written in its files, and
/// wherever a link in them leads.
#[test]
fn nothing_outside_the_isolated_home_is_read() {
    let persons = Home::with("background = #ff0000\n");
    let outside = persons.path().join(".config/ghostty/config.ghostty");
    let home = Home::new();
    let read = |config: &str| {
        home.write(".config/ghostty/config", config);
        let mut places = Places::new(home.path(), None);
        places.within = Some(home.path().to_owned());
        Reader::new(places, Keybinds::new(), |_: &Binding| true).read(Appearance::Dark)
    };
    let refuses = |loaded: Loaded| {
        assert_eq!(loaded.config.background, None);
        assert_eq!(loaded.not_applied.len(), 1);
        assert!(loaded.not_applied[0].reason.to_string().contains("isolated"));
        assert!(loaded.files.iter().all(|file| file.starts_with(home.path())));
    };
    refuses(read(&format!("config-file = {}\n", outside.display())));
    refuses(read(&format!("config-file = ?{}\n", outside.display())));
    refuses(read(&format!("theme = {}\n", outside.display())));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, home.path().join(".config/ghostty/link")).unwrap();
        refuses(read("config-file = link\n"));
        std::os::unix::fs::symlink(&outside, home.path().join(".config/ghostty/config.ghostty"))
            .unwrap();
        refuses(read(""));
        fs::remove_file(home.path().join(".config/ghostty/config.ghostty")).unwrap();
    }
    let inside = home.write("inside", "background = #00ff00\n");
    let loaded = read(&format!("config-file = {}\n", inside.display()));
    assert_eq!(loaded.config.background, Some(Rgb::new(0, 255, 0)));
}
