//! What an image is built for, or what an engine runs on, as Docker says a
//! platform: `linux/amd64`, `linux/arm/v7`; and an image that runs
//! translated here, in the words the page and the agents use.

use std::fmt;

use crate::models::{ContainerState, ContainerSummary};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Platform {
    pub os: String,
    /// Go's names, as images say them: amd64, arm64, arm, 386, ppc64le,
    /// s390x, riscv64.
    pub architecture: String,
    /// arm's v7 and v6; None for the others, whose variants don't change
    /// what runs them.
    pub variant: Option<String>,
}

fn given(text: Option<&str>) -> Option<String> {
    text.filter(|text| !text.is_empty()).map(str::to_lowercase)
}

impl Platform {
    pub fn new(architecture: &str, variant: Option<&str>, os: &str) -> Platform {
        Platform {
            os: os.to_owned(),
            architecture: architecture.to_owned(),
            variant: variant.map(str::to_owned),
        }
    }

    /// An image's inspect data (`Os`, `Architecture`, `Variant`). None when it
    /// says no architecture. arm64's `v8` is dropped, as containerd drops it.
    pub fn of_image(
        os: Option<&str>,
        architecture: Option<&str>,
        variant: Option<&str>,
    ) -> Option<Platform> {
        let architecture = given(architecture)?;
        let os = given(os).unwrap_or_else(|| "linux".to_owned());
        let variant =
            if matches!(architecture.as_str(), "arm64" | "amd64") { None } else { given(variant) };
        Some(Platform { os, architecture, variant })
    }

    /// The engine's, from `/info`: its `Architecture` is the host's
    /// `uname -m`, its `OSType` Go's.
    pub fn of_engine(machine: Option<&str>, os: Option<&str>) -> Option<Platform> {
        let machine = given(machine)?;
        let (architecture, variant) = match machine.as_str() {
            "x86_64" | "amd64" => ("amd64".to_owned(), None),
            "aarch64" | "arm64" => ("arm64".to_owned(), None),
            "armv7l" | "armv7" => ("arm".to_owned(), Some("v7".to_owned())),
            "armv6l" | "armv6" => ("arm".to_owned(), Some("v6".to_owned())),
            "i386" | "i686" => ("386".to_owned(), None),
            _ => (machine, None),
        };
        Some(Platform {
            os: given(os).unwrap_or_else(|| "linux".to_owned()),
            architecture,
            variant,
        })
    }

    /// `arm/v7`: what a badge says.
    pub fn short(&self) -> String {
        match &self.variant {
            Some(variant) => format!("{}/{variant}", self.architecture),
            None => self.architecture.clone(),
        }
    }

    /// Whether `engine` runs it without translating: the same architecture,
    /// or 32-bit x86 on amd64.
    pub fn runs_natively_on(&self, engine: &Platform) -> bool {
        self.architecture == engine.architecture
            || (self.architecture == "386" && engine.architecture == "amd64")
    }

    /// The name its image can be pulled by: the list's, unless the list
    /// says the image's id, when only inspect's `reference` names it.
    pub fn name_to_pull(container: &ContainerSummary, reference: Option<&str>) -> Option<String> {
        let image = &container.image;
        let id = container.image_id.as_deref().unwrap_or("").replace("sha256:", "");
        let by_id = container.lists_image_by_id()
            || (image.chars().count() >= 12
                && image.chars().all(|it| it.is_ascii_hexdigit())
                && id.starts_with(image.as_str()));
        if !by_id {
            return (!image.is_empty()).then(|| image.clone());
        }
        let reference = reference?;
        if reference.is_empty() || reference.starts_with("sha256:") || id.starts_with(reference) {
            return None;
        }
        Some(reference.to_owned())
    }
}

/// `linux/arm/v7`, as `--platform` takes it.
impl fmt::Display for Platform {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}/{}", self.os, self.short())
    }
}

/// An image that runs translated here: built for another architecture than
/// the engine's — amd64 on Apple silicon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emulation {
    pub image: Platform,
    pub engine: Platform,
}

impl Emulation {
    /// None when either isn't known, when the image runs natively, or when
    /// the os differs: that doesn't run at all.
    pub fn new(image: Option<&Platform>, engine: Option<&Platform>) -> Option<Emulation> {
        let (image, engine) = (image?, engine?);
        if image.os != engine.os || image.runs_natively_on(engine) {
            return None;
        }
        Some(Emulation { image: image.clone(), engine: engine.clone() })
    }

    /// `Emulated: linux/amd64 on a linux/arm64 engine`.
    pub fn title(&self) -> String {
        format!("Emulated: {} on a {} engine", self.image, self.engine)
    }

    pub fn summary(&self) -> &'static str {
        "The engine translates every instruction (Rosetta or QEMU): slower, often several times over, and some programs crash under it."
    }

    /// What runs it natively, for how it was made. `built`: whether its
    /// project's files build the service, None while they aren't read.
    pub fn advice(&self, container: &ContainerSummary, built: Option<bool>) -> String {
        let native = self.engine.short();
        let (image, image_short) = (self.image.to_string(), self.image.short());
        let pick = format!(
            "A “platform: {image}” in the compose file, or DOCKER_DEFAULT_PLATFORM in your shell, picks {image_short} again."
        );
        let service = Self::is_service(container);
        let mut text = if service && built == Some(true) {
            format!(
                "Compose built it for {image_short}. Built again for {native} it runs natively — unless the compose file says “platform: {image}”."
            )
        } else if service && built == Some(false) {
            format!(
                "If its image has a variant for {native}, pulling that and recreating the service runs it natively. {pick}"
            )
        } else if service {
            format!(
                "Recreated for {native} it runs natively: built again, if its compose file builds it, else from its image's {native} variant, if it has one. {pick}"
            )
        } else {
            format!(
                "If its image has a variant for {native}, pull that and make the container again (Run Another Like It…). An image with none can be built for it: docker build --platform {}.",
                self.engine
            )
        };
        let state: ContainerState = container.container_state();
        if !state.is_up() && container.exit_code().unwrap_or(0) != 0 {
            text.push_str(&format!(
                " Where nothing emulates {image_short} it can't start at all: “exec format error”."
            ));
        }
        text
    }

    /// The image's own box.
    pub fn image_advice(&self) -> String {
        format!(
            "Built for {}: this engine runs it emulated, slower. If it has a variant for {}, pulling that one runs natively.",
            self.image, self.engine
        )
    }

    /// The container's verb, which the box's button is too.
    pub fn verb_title(&self, container: &ContainerSummary, built: Option<bool>) -> String {
        let short = self.engine.short();
        if !Self::is_service(container) {
            return format!("Pull the {short} Variant in a Tab");
        }
        if built == Some(true) {
            format!("Rebuild as {short} in a Tab")
        } else {
            format!("Recreate as {short} in a Tab")
        }
    }

    /// A compose project's service: a one-off (`compose run`) isn't one.
    pub fn is_service(container: &ContainerSummary) -> bool {
        container.compose_project().is_some()
            && container.compose_service().is_some()
            && !container.is_one_off()
    }

    /// The image's verb: a pull through the engine.
    pub fn image_verb_title(&self) -> String {
        format!("Pull the {} Variant", self.engine.short())
    }

    /// What a badge's help says.
    pub fn help(&self) -> String {
        format!("{} — slower. Its detail says what to do.", self.title())
    }
}
