//! What a compose project's Down says of its volumes (DOCK-G4, Swift's
//! `ComposeDown`): each by name and size, staying — or, for Down and Remove
//! Volumes (`down -v`), going with their data. Pure.

use crate::bytes;
use crate::models::VolumeSummary;

/// The project's volumes, as Compose labels them, largest first; those
/// without a size last, each by name.
pub fn volumes(project: &str, volumes: &[VolumeSummary]) -> Vec<VolumeSummary> {
    let mut its: Vec<VolumeSummary> =
        volumes.iter().filter(|it| it.compose_project() == Some(project)).cloned().collect();
    let size = |it: &VolumeSummary| it.usage_data.as_ref().map_or(-1, |it| it.size);
    its.sort_by(|a, b| size(b).cmp(&size(a)).then_with(|| a.name.cmp(&b.name)));
    its
}

/// `name (12 MB)`, the size when the engine said one.
pub fn line(volume: &VolumeSummary) -> String {
    match volume.usage_data.as_ref().map(|it| it.size).filter(|it| *it >= 0) {
        Some(size) => format!("{} ({})", volume.short_name(), bytes::string(size, false)),
        None => volume.short_name(),
    }
}

/// The question's words. `listed`: whether the engine's volumes have been
/// read — before, they can't be named.
pub fn detail(removing_volumes: bool, volumes: &[VolumeSummary], listed: bool) -> String {
    let named: Vec<String> = volumes.iter().map(line).collect();
    let named = named.join(", ");
    let head = "Its containers and its networks are removed.";
    if !removing_volumes {
        if volumes.is_empty() {
            return format!("{head} Its volumes stay.");
        }
        return format!("{head} Its volumes stay: {named}.");
    }
    let going = " With -v its volumes go too, and their data with them";
    if volumes.is_empty() {
        let rest = if listed { ": it has none named." } else { " — named and anonymous." };
        return format!("{head}{going}{rest}");
    }
    format!("{head}{going}: {named}.")
}
