//! From the list of releases to a checked file (docs/rust.md, Updates).

use std::path::{Path, PathBuf};

use overterm_net::Cancel;

use crate::channel::{self, Asset, Published};
use crate::fetch::{Client, Failure};
use crate::target::{self, Arch, Kind};
use crate::verify::{self, PublicKey, Refusal};

/// A newer release, and its file for this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub release: Published,
    pub asset: Asset,
    pub kind: Kind,
}

/// What the list says for this copy of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    UpToDate,
    Available(Offer),
    /// A newer release with no file for this system and processor (or more
    /// than one): only its page is offered.
    NoFile {
        release: Published,
    },
}

/// The newest release after `current`, and its file of `kind` for `arch`.
pub fn find(releases: &[Published], current: &str, kind: Kind, arch: Arch) -> Found {
    let Some(release) = channel::newest(releases, current) else { return Found::UpToDate };
    match target::pick(&release.assets, kind, arch) {
        Some(asset) => {
            Found::Available(Offer { release: release.clone(), asset: asset.clone(), kind })
        }
        None => Found::NoFile { release: release.clone() },
    }
}

/// The offer's file in `folder`, checked: the release's sums signed by `key`,
/// the file named in them, GitHub's digest agreeing, the bytes hashing to the
/// sum. Without a key, or a release without a signature, nothing is
/// downloaded.
pub async fn fetch(
    client: &Client,
    offer: &Offer,
    key: Option<&PublicKey>,
    folder: &Path,
    cancel: &Cancel,
) -> Result<PathBuf, Failure> {
    let key = key.ok_or(Failure::Check(Refusal::NoKey))?;
    let assets = &offer.release.assets;
    let (Some(sums), Some(signature)) =
        (target::named(assets, target::SUMS), target::named(assets, target::SIGNATURE))
    else {
        return Err(Failure::Check(Refusal::Unsigned));
    };
    let sums = client.asset_bytes(sums, cancel).await?;
    let signature = client.asset_bytes(signature, cancel).await?;
    let sums = verify::trusted_sums(&sums, &signature, key).map_err(Failure::Check)?;
    let sha256 = verify::expected(&sums, &offer.asset.name, offer.asset.digest.as_deref())
        .map_err(Failure::Check)?;
    client.download(&offer.asset, &sha256, folder, cancel).await
}
