use std::fmt::Write as _;

use proptest::prelude::*;

use super::*;

const DEPLOYMENT: &str = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\n  \
                          namespace: shop\nspec:\n  template: {}\n";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(root: &Path, paths: &[&str]) -> Manifests {
    Manifests::read(root, paths.iter().copied(), Limits::default())
}

/// What a file of this text names.
fn of(text: &str) -> Manifests {
    let mut read = Manifests { files: 1, ..Manifests::default() };
    read.take("shop.yaml", text, false);
    read
}

fn named(read: &Manifests) -> Vec<String> {
    read.objects().map(ToString::to_string).collect()
}

#[test]
fn a_document_names_an_object() {
    for (text, objects) in [
        (DEPLOYMENT, vec!["Deployment shop/api"]),
        // Several in a file, and one that says no namespace.
        (
            "kind: Service\napiVersion: v1\nmetadata: {name: api}\n---\n# nothing\n---\n\
             {\"apiVersion\": \"batch/v1\", \"kind\": \"Job\", \"metadata\": {\"name\": \"sync\", \"namespace\": \"shop\"}}\n",
            vec!["Service api", "Job shop/sync"],
        ),
        // Written in every way there is.
        (
            "\u{feff}%YAML 1.2\n---\n!!map\n'apiVersion': &version \"v1\"\n\"kind\": 'Service'\nmetadata: &it\n  \
             labels: {name: other}\n  name: 'api'\n  namespace: \"sh\\u006fp\"\n",
            vec!["Service shop/api"],
        ),
        ("apiVersion: v1\r\nkind: Service\r\nmetadata:\r\n  name: api\r\n", vec!["Service api"]),
        // Nothing is no name.
        (
            "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n  namespace: null\n",
            vec!["Service api"],
        ),
        (
            "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n  namespace:\n",
            vec!["Service api"],
        ),
        (
            "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n  namespace: ''\n",
            vec!["Service api"],
        ),
        (
            "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n  namespace: 'null'\n",
            vec!["Service null/api"],
        ),
        // What names no object of a cluster.
        ("apiVersion: v1\nkind: Service\nmetadata:\n  namespace: shop\n", vec![]),
        ("x: &it {name: api}\napiVersion: v1\nkind: Service\nmetadata: *it\n", vec![]),
        ("apiVersion: v1\nkind: List\nmetadata:\n  name: api\n", vec![]),
        ("apiVersion: v1\nkind: Service\nmetadata:\n  name: ../../etc\n", vec![]),
        ("apiVersion: v1\nkind: --all\nmetadata:\n  name: api\n", vec![]),
        ("apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n  namespace: -n\n", vec![]),
        ("apiVersion: a b/v1\nkind: Service\nmetadata:\n  name: api\n", vec![]),
        ("- apiVersion: v1\n  kind: Service\n  metadata: {name: api}\n", vec![]),
        ("name: CI\non: push\nenv:\n  TOKEN: ${{ secrets.TOKEN }}\n", vec![]),
        ("just words", vec![]),
        ("", vec![]),
    ] {
        let read = of(text);
        assert_eq!(named(&read), objects, "{text:?}: {read:?}");
        assert_eq!((read.templates, read.unread), (0, 0), "{text:?}");
    }
}

/// GitHub's own braces have a `$` before them.
#[test]
fn a_workflow_is_no_template() {
    for (text, templates, unread) in [
        ("name: Build ${{ github.ref }}\non: push\n", 0, 0),
        ("run-name: ${{ x }}\njobs: [unclosed\n", 0, 1),
        // Others in the same text, or a `$` that is somewhere else, are a template's.
        ("name: ${{ github.ref }}-{{ .Release.Name }}\n", 1, 0),
        ("name: $ {{ .Release.Name }}\n", 1, 0),
        ("name: ${{{ .Values.variable }}}\n", 1, 0),
        ("run-name: ${{ x }}\n{{- if .Values.jobs }}\njobs: [unclosed\n", 1, 0),
    ] {
        let read = of(text);
        assert_eq!((read.templates, read.unread), (templates, unread), "{text}");
    }
}

#[test]
fn a_template_is_counted_and_not_guessed() {
    for text in [
        // No YAML until it is rendered.
        "{{- if .Values.enabled }}\napiVersion: v1\nkind: Service\n{{- end }}\n",
        "apiVersion: v1\nkind: Service\nmetadata:\n  name: {{ .Release.Name }}-api\n",
        // YAML by chance.
        "apiVersion: v1\nkind: Service\nmetadata:\n  name: {{ .Release.Name }}\n",
        "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n  namespace: '{{ .Release.Namespace }}'\n",
        "apiVersion: {{ .Values.version }}\nkind: Service\nmetadata:\n  name: api\n",
        "apiVersion: v1\nkind: Service\nmetadata: {{ .Values.metadata }}\n",
        "{{ .Values.extra }}\n",
    ] {
        let read = of(text);
        assert_eq!(named(&read), [""; 0], "{text}");
        assert_eq!((read.templates, read.unread), (1, 0), "{text}");
        assert_eq!(read.unread(), ["1 Helm template not rendered"]);
    }
    // One in the words of an alert leaves the file what it is, and one document that is a
    // template leaves the others.
    let alert = format!(
        "{DEPLOYMENT}---\napiVersion: monitoring.coreos.com/v1\nkind: PrometheusRule\nmetadata:\n  \
         name: api\nspec:\n  summary: \"{{{{ $labels.pod }}}} is down\"\n---\napiVersion: v1\n\
         kind: Service\nmetadata:\n  name: {{{{ .Release.Name }}}}\n"
    );
    let read = of(&alert);
    assert_eq!(named(&read), ["Deployment shop/api", "PrometheusRule api"]);
    assert_eq!(read.templates, 1);
    // And a file that is neither.
    let read = of("a: [\n");
    assert_eq!(read.unread(), ["1 file not read as YAML"]);
}

#[test]
fn a_kustomization_that_renames_is_said() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "a/kustomization.yaml", "namePrefix: prod-\nresources: [api.yaml]\n");
    write(folder.path(), "b/Kustomization.YML", "resources: [api.yaml]\n");
    let whole = "apiVersion: kustomize.config.k8s.io/v1beta1\nkind: Component\nnameSuffix: -b\n";
    write(folder.path(), "c/component.yaml", whole);
    write(folder.path(), "d/kustomization.yaml", "namePrefix: ''\n");
    let paths =
        ["a/kustomization.yaml", "b/Kustomization.YML", "c/component.yaml", "d/kustomization.yaml"];
    let read = read(folder.path(), &paths);
    assert_eq!(read.unread(), ["2 kustomizations whose namePrefix or nameSuffix isn't applied"]);
    // Flux's object of the same name is one.
    let flux = "apiVersion: kustomize.toolkit.fluxcd.io/v1\nkind: Kustomization\nmetadata:\n  name: apps\n";
    assert_eq!(named(&of(flux)), ["Kustomization apps"]);
}

#[test]
fn what_is_to_try_something_out_is_passed_over() {
    let folder = tempfile::tempdir().unwrap();
    let paths = [
        "deploy/api.yaml",
        "apps/checkout/base/api.yml",
        "apps/readme.yaml",
        "Charts/Shop/templates/api.yaml",
        "charts/shop/tests/api.yaml",
        "Examples/api.yaml",
        "vendor/x/apps/theirs/api.yaml",
    ];
    for path in paths {
        write(folder.path(), path, DEPLOYMENT);
    }
    let read = read(folder.path(), &paths);
    assert_eq!(read.compared(), "4 manifests compared");
    assert_eq!(read.unread(), ["3 files under test or example folders passed over"]);
    let api = read.objects().next().unwrap().clone();
    assert_eq!(read.files_of(&api), &paths[..4]);
    // Right under a folder of what is to be deployed, and never a file.
    assert!(read.has_folder("checkout") && read.has_folder("shop"));
    assert!(
        !read.has_folder("readme.yaml") && !read.has_folder("base") && !read.has_folder("theirs")
    );
    assert_eq!(Manifests::default().compared(), "no manifest in this checkout");
}

#[cfg(unix)]
#[test]
fn no_link_is_followed_and_nothing_but_files_is_read() {
    use std::os::unix::fs::symlink;
    let folder = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "api.yaml", DEPLOYMENT);
    let root = folder.path();
    write(root, "real.yaml", DEPLOYMENT);
    symlink(outside.path().join("api.yaml"), root.join("file.yaml")).unwrap();
    symlink(outside.path(), root.join("folder")).unwrap();
    symlink(root.join("real.yaml"), root.join("inside.yaml")).unwrap();
    symlink("nowhere", root.join("dead.yaml")).unwrap();
    fs::create_dir(root.join("folder.yaml")).unwrap();
    write(root, "long.yaml", &format!("{DEPLOYMENT}#{}", " ".repeat(256 << 10)));
    fs::write(root.join("binary.yaml"), b"apiVersion: \xff\xfe").unwrap();
    let status = std::process::Command::new("mkfifo").arg(root.join("pipe.yaml")).status();
    assert!(status.unwrap().success());
    let paths = [
        "real.yaml",
        "file.yaml",
        "folder/api.yaml",
        "inside.yaml",
        "dead.yaml",
        "folder.yaml",
        "long.yaml",
        "binary.yaml",
        "pipe.yaml",
        "gone.yaml",
        "../api.yaml",
        "/etc/api.yaml",
        "a//api.yaml",
        "",
    ];
    let read = read(root, &paths);
    assert_eq!(read.compared(), "1 manifest compared");
    assert_eq!(read.unread(), ["4 links not followed", "9 files not read as YAML"]);
    // Whose own folder is a link reads all the same.
    let link = outside.path().join("checkout");
    symlink(root, &link).unwrap();
    assert_eq!(self::read(&link, &["real.yaml"]).compared(), "1 manifest compared");
}

#[test]
fn a_big_checkout_is_read_so_far_and_that_is_said() {
    let folder = tempfile::tempdir().unwrap();
    let mut paths = Vec::new();
    for at in 0..5 {
        let path = format!("{at}.yaml");
        write(folder.path(), &path, &DEPLOYMENT.replace("name: api", &format!("name: api-{at}")));
        paths.push(path);
    }
    let read = |limits| Manifests::read(folder.path(), paths.iter().map(|path| &**path), limits);
    let few = read(Limits { files: 3, ..Limits::default() });
    assert_eq!(
        (few.compared(), few.unread()),
        ("3 manifests compared".into(), vec!["only 3 files read".into()])
    );
    let little = read(Limits { bytes: DEPLOYMENT.len() * 2 + 4, ..Limits::default() });
    assert_eq!(little.objects().count(), 2);
    assert_eq!(little.unread(), ["only 0 MB of them read"]);
}

#[test]
fn a_deep_file_costs_no_more_than_its_length() {
    for text in
        ["[".repeat(200_000), "{a: ".repeat(60_000), "- ".repeat(100_000), "? ".repeat(100_000)]
    {
        let read = of(&text);
        assert_eq!(named(&read), [""; 0]);
    }
    // Aliases are never followed, so none grows.
    let mut text = String::from("a: &a [x, x]\n");
    for (at, name) in ('b'..='z').enumerate() {
        let before = char::from(b'a' + at as u8);
        writeln!(text, "{name}: &{name} [*{before}, *{before}]").unwrap();
    }
    text += "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\n";
    assert_eq!(named(&of(&text)), ["Service api"]);
}

proptest! {
    /// Any text at all is read, and what it names could be in a cluster.
    #[test]
    fn any_text_is_read(text in "[a-z{}\\[\\]:,'\"&*!|>%#? \\n\\t-]{0,80}", before in any::<bool>()) {
        let text = if before { format!("{DEPLOYMENT}---\n{text}") } else { text };
        for object in of(&text).objects() {
            prop_assert!(is_kind(&object.kind) && is_name(&object.name));
        }
    }
}
